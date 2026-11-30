//! Daemon state and the logic tying everything together. Runs on the main thread only.

use crate::config::{Config, PauseWhen};
use crate::events::*;
use crate::plugins::{Registry, Running, Spawner};
use crate::shellwp::{parse_color, Monitor, Originals, Shell};
use crate::{autostart, desktop, imageconv, log, pause, tray};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;
use wp_protocol::plugin::{HostCommand, PluginEvent};
use wp_protocol::*;

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "jfif", "png", "bmp", "dib", "tif", "tiff", "webp", "heic", "avif"];
const RESTART_WINDOW: Duration = Duration::from_secs(60);
const MAX_RESTARTS: usize = 3;

enum Handler {
    Image,
    Color((u8, u8, u8)),
    Slideshow,
    Plugin(Box<PluginInfo>),
}

struct Slideshow {
    files: Vec<PathBuf>,
    idx: usize,
    interval: Duration,
    next: Instant,
}

struct PluginSlot {
    info: PluginInfo,
    host: HWND,
    proc: Option<Running>,
    starts: Vec<Instant>,
    retry_at: Option<Instant>,
    error: Option<String>,
    paused: bool,
}

enum Kind {
    Image,
    Color,
    Slideshow(Slideshow),
    // Boxed: it is much bigger than the other variants.
    Plugin(Box<PluginSlot>),
    Failed(String),
}

struct Slot {
    wallpaper: Wallpaper,
    monitor: Monitor,
    kind: Kind,
}

pub struct Daemon {
    cfg: Config,
    cfg_path: PathBuf,
    plugin_dirs: Vec<PathBuf>,
    registry: Registry,
    shell: Option<Shell>,
    /// What Windows showed before we put a picture or colour on each monitor.
    originals: Originals,
    monitors: Vec<Monitor>,
    layer: Option<desktop::Layer>,
    slots: HashMap<String, Slot>,
    spawner: Spawner,
    hwnd: HWND,
    hinst: HINSTANCE,
    hooks: Vec<HWINEVENTHOOK>,
    user_paused: bool,
    /// Whether our icon is currently in the notification area.
    tray_shown: bool,
    locked: bool,
    on_battery: bool,
    force_reapply: bool,
    pub quit: bool,
}

impl Daemon {
    pub fn new(cfg_path: PathBuf, plugin_dirs: Vec<PathBuf>, spawner: Spawner, hwnd: HWND, hinst: HINSTANCE) -> Daemon {
        let cfg = Config::load(&cfg_path).unwrap_or_else(|e| {
            log!("config error, using defaults: {e}");
            Config::default()
        });
        let shell = Shell::new().map_err(|e| log!("IDesktopWallpaper unavailable: {e}")).ok();
        Daemon {
            cfg,
            cfg_path,
            registry: Registry::scan(&plugin_dirs),
            plugin_dirs,
            shell,
            originals: Originals::load(),
            monitors: Vec::new(),
            layer: None,
            slots: HashMap::new(),
            spawner,
            hwnd,
            hinst,
            hooks: Vec::new(),
            user_paused: false,
            tray_shown: false,
            locked: false,
            on_battery: pause::on_battery(),
            force_reapply: false,
            quit: false,
        }
    }

    // ---- event entry points ------------------------------------------------------

    pub fn drain(&mut self, rx: &Receiver<MainMsg>) {
        while let Ok(msg) = rx.try_recv() {
            match msg {
                MainMsg::Ipc(req, reply) => {
                    // Status polls (the GUI sends one every 2 s) change nothing; don't trim on them.
                    let changes = !matches!(req, Request::Status | Request::Plugins);
                    let resp = self.handle(req);
                    let _ = reply.send(resp);
                    if changes {
                        trim_memory();
                    }
                }
                MainMsg::Plugin { gen, event } => self.on_plugin_event(gen, event),
                MainMsg::Exited { gen, code } => self.on_plugin_exit(gen, code),
                MainMsg::HostDone(h) => desktop::destroy(HWND(h as *mut _)),
            }
        }
    }

    pub fn on_event(&mut self, ev: usize, arg: isize) {
        match ev {
            EV_DISPLAY => self.schedule_reapply(false),
            EV_EXPLORER => {
                log!("Explorer restarted, rebuilding");
                // A new taskbar has no icons; put ours back.
                self.update_tray(true);
                self.schedule_reapply(true)
            }
            EV_TRAY_OPEN => self.open_settings(),
            EV_TRAY_MENU => tray::show_menu(self.hwnd, self.user_paused, autostart::is_enabled()),
            EV_TRAY_CMD => match arg as usize {
                tray::CMD_OPEN => self.open_settings(),
                tray::CMD_PAUSE => self.set_user_paused(!self.user_paused),
                tray::CMD_AUTOSTART => {
                    if let Err(e) = autostart::set(!autostart::is_enabled()) {
                        log!("couldn't change start with Windows: {e}");
                    }
                }
                tray::CMD_QUIT => self.quit = true,
                _ => {}
            },
            EV_FOREGROUND => self.evaluate_pause(),
            EV_POWER => {
                self.on_battery = pause::on_battery();
                self.evaluate_pause();
            }
            EV_LOCK => {
                self.locked = true;
                self.evaluate_pause();
            }
            EV_UNLOCK => {
                self.locked = false;
                self.evaluate_pause();
            }
            EV_QUIT => self.quit = true,
            _ => {}
        }
    }

    pub fn on_timer(&mut self, id: usize) {
        match id {
            TIMER_POLL => self.evaluate_pause(),
            TIMER_SLIDESHOW => self.advance_slideshows(),
            TIMER_REAPPLY => {
                self.kill_timer(TIMER_REAPPLY);
                let force = std::mem::take(&mut self.force_reapply);
                self.apply_all(force);
            }
            TIMER_RETRY => self.retry_plugins(),
            _ => {}
        }
    }

    fn schedule_reapply(&mut self, force: bool) {
        self.force_reapply |= force;
        if force {
            self.layer = None;
        }
        // Debounce: display changes arrive in bursts.
        self.set_timer(TIMER_REAPPLY, Duration::from_millis(1500));
    }

    // ---- applying wallpapers ---------------------------------------------------------

    /// Make every monitor match the config. With `force`, restart everything.
    pub fn apply_all(&mut self, force: bool) {
        self.monitors = self.shell.as_ref().map(|s| s.monitors()).unwrap_or_default();
        if force {
            self.layer = None;
        }
        let present: HashSet<String> = self.monitors.iter().map(|m| m.id.clone()).collect();
        let gone: Vec<String> = self.slots.keys().filter(|k| !present.contains(*k)).cloned().collect();
        for id in gone {
            if let Some(s) = self.slots.remove(&id) {
                self.stop_slot(s);
            }
        }

        for m in self.monitors.clone() {
            let want = self.cfg.wallpaper_for(&m.id, m.index).cloned();
            if !force {
                let keep = match (self.slots.get(&m.id), &want) {
                    (None, None) => true,
                    (Some(s), Some(w)) => {
                        s.wallpaper == *w
                            && s.monitor.rect == m.rect
                            && match &s.kind {
                                Kind::Failed(_) => false,
                                Kind::Plugin(p) => desktop::alive(p.host),
                                _ => true,
                            }
                    }
                    _ => false,
                };
                if keep {
                    if let Some(s) = self.slots.get_mut(&m.id) {
                        s.monitor.index = m.index;
                    }
                    continue;
                }
            }
            if let Some(s) = self.slots.remove(&m.id) {
                self.stop_slot(s);
            }
            if let Some(w) = want {
                let slot = self.start_slot(&m, w);
                self.slots.insert(m.id.clone(), slot);
            }
        }
        self.restore_originals();
        self.update_timers();
        self.evaluate_pause();
    }

    /// Monitors that no longer show a picture, colour or slideshow of ours get back
    /// whatever Windows showed before.
    fn restore_originals(&mut self) {
        let Some(shell) = &self.shell else { return };
        for m in &self.monitors {
            let ours = self
                .slots
                .get(&m.id)
                .is_some_and(|s| matches!(s.kind, Kind::Image | Kind::Color | Kind::Slideshow(_)));
            if ours || !self.originals.is_saved(&m.id) {
                continue;
            }
            match self.originals.restore(shell, &m.id) {
                Some(img) if img.is_empty() => log!("monitor {}: back to the Windows background colour", m.index),
                Some(img) => log!("monitor {}: back to the Windows wallpaper {img}", m.index),
                None => log!("monitor {}: wallpaper was changed in Windows, leaving it", m.index),
            }
        }
    }

    fn resolve(&self, wp: &Wallpaper) -> Result<Handler, String> {
        let src = wp.source.trim();
        if let Some(name) = wp.plugin.as_deref().filter(|n| !n.is_empty()) {
            return match name {
                "image" => Ok(Handler::Image),
                "slideshow" => Ok(Handler::Slideshow),
                "color" => parse_color(src).map(Handler::Color).ok_or_else(|| format!("bad colour {src:?}")),
                _ => self
                    .registry
                    .by_name(name)
                    .cloned()
                    .map(|p| Handler::Plugin(Box::new(p)))
                    .ok_or_else(|| format!("no plugin named '{name}' is installed")),
            };
        }
        if src.starts_with('#') {
            return parse_color(src).map(Handler::Color).ok_or_else(|| format!("bad colour {src:?}"));
        }
        if let Some(scheme) = url_scheme(src) {
            // A YouTube link or a .mp4 on a web server is a video, not a web page.
            let (host, ext) = url_host_and_ext(src);
            let by_host = host.as_deref().and_then(|h| self.registry.by_host(h));
            let by_ext = ext.as_deref().and_then(|e| self.registry.by_extension(e));
            return by_host
                .or(by_ext)
                .or_else(|| self.registry.by_scheme(&scheme))
                .cloned()
                .map(|p| Handler::Plugin(Box::new(p)))
                .ok_or_else(|| format!("no plugin handles {scheme}:// links"));
        }
        let path = Path::new(src);
        if !path.exists() {
            return Err(format!("{src} does not exist"));
        }
        if path.is_dir() {
            if path.join("index.html").is_file() {
                if let Some(p) = self.registry.by_extension("html") {
                    return Ok(Handler::Plugin(Box::new(p.clone())));
                }
            }
            if let Some(p) = self.registry.by_extension("dir") {
                return Ok(Handler::Plugin(Box::new(p.clone())));
            }
            return Ok(Handler::Slideshow);
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if let Some(p) = self.registry.by_extension(&ext) {
            return Ok(Handler::Plugin(Box::new(p.clone())));
        }
        if IMAGE_EXTS.contains(&ext.as_str()) {
            return Ok(Handler::Image);
        }
        Err(format!("no plugin handles .{ext} files"))
    }

    fn start_slot(&mut self, m: &Monitor, wp: Wallpaper) -> Slot {
        let kind = match self.start_kind(m, &wp) {
            Ok(k) => k,
            Err(e) => {
                log!("monitor {}: {e}", m.index);
                Kind::Failed(e)
            }
        };
        Slot { wallpaper: wp, monitor: m.clone(), kind }
    }

    fn start_kind(&mut self, m: &Monitor, wp: &Wallpaper) -> Result<Kind, String> {
        let handler = self.resolve(wp)?;
        let shell = self.shell.as_ref().ok_or("the shell wallpaper API is unavailable")?;
        match handler {
            Handler::Image => {
                let shown = imageconv::displayable(&wp.source)?;
                self.originals.remember(shell, &m.id);
                shell.set_fit(wp.fit.unwrap_or_default());
                shell.set_image(&m.id, &shown).map_err(|e| e.to_string())?;
                self.originals.set_ours(shell, &m.id);
                log!("monitor {}: image {}", m.index, wp.source);
                Ok(Kind::Image)
            }
            Handler::Color(rgb) => {
                self.originals.remember(shell, &m.id);
                shell.set_color(&m.id, rgb)?;
                self.originals.set_ours(shell, &m.id);
                Ok(Kind::Color)
            }
            Handler::Slideshow => {
                let recursive = opt_flag(wp, "recursive", false);
                let mut files = Vec::new();
                list_images(Path::new(&wp.source), recursive, &mut files);
                if files.is_empty() {
                    return Err(format!("no images in {}", wp.source));
                }
                files.sort();
                if opt_flag(wp, "shuffle", false) {
                    shuffle(&mut files);
                }
                let secs = wp.options.get("interval").and_then(|s| s.parse().ok()).unwrap_or(600u64).max(5);
                let first = imageconv::displayable(&files[0].display().to_string())?;
                self.originals.remember(shell, &m.id);
                shell.set_fit(wp.fit.unwrap_or_default());
                shell.set_image(&m.id, &first).map_err(|e| e.to_string())?;
                self.originals.set_ours(shell, &m.id);
                log!("monitor {}: slideshow of {} images every {secs}s", m.index, files.len());
                let interval = Duration::from_secs(secs);
                Ok(Kind::Slideshow(Slideshow { files, idx: 0, interval, next: Instant::now() + interval }))
            }
            Handler::Plugin(info) => {
                let layer = self.ensure_layer()?;
                let host = desktop::create_host(&layer, m.rect, self.hinst)
                    .map_err(|e| format!("couldn't create the desktop host window: {e}"))?;
                let mut ps = PluginSlot {
                    info: *info,
                    host,
                    proc: None,
                    starts: vec![Instant::now()],
                    retry_at: None,
                    error: None,
                    paused: false,
                };
                match self.spawner.spawn(&ps.info, wp, host, m) {
                    Ok(r) => ps.proc = Some(r),
                    Err(e) => {
                        desktop::destroy(host);
                        return Err(e);
                    }
                }
                Ok(Kind::Plugin(Box::new(ps)))
            }
        }
    }

    fn ensure_layer(&mut self) -> Result<desktop::Layer, String> {
        if let Some(l) = self.layer.filter(|l| l.alive()) {
            return Ok(l);
        }
        let l = desktop::find_layer().ok_or("couldn't find the desktop window (is Explorer running?)")?;
        log!("desktop layer: {}", if l.raised { "raised (24H2+)" } else { "legacy WorkerW" });
        self.layer = Some(l);
        Ok(l)
    }

    fn stop_slot(&mut self, slot: Slot) {
        if let Kind::Plugin(ps) = slot.kind {
            desktop::hide(ps.host);
            match ps.proc {
                // Destroy the host only once the plugin's windows inside it are gone;
                // destroying a parent of a hung cross-process child can block us.
                Some(r) => r.stop(self.spawner.waker.clone(), MainMsg::HostDone(ps.host.0 as isize)),
                None => desktop::destroy(ps.host),
            }
            if let Some(shell) = &self.shell {
                shell.refresh(&slot.monitor.id);
            }
        }
    }

    // ---- tray icon -------------------------------------------------------------------

    /// Show or hide the tray icon to match the settings. `again` re-adds it even if we
    /// think it's there (after Explorer restarts, the old one is gone).
    pub fn update_tray(&mut self, again: bool) {
        let want = self.cfg.general.tray_icon;
        if want && (again || !self.tray_shown) {
            self.tray_shown = tray::add(self.hwnd, &self.tray_tip());
        } else if !want && self.tray_shown {
            tray::remove(self.hwnd);
            self.tray_shown = false;
        }
    }

    fn tray_tip(&self) -> String {
        if self.user_paused {
            "wallpaperd (live wallpapers paused)".into()
        } else {
            "wallpaperd".into()
        }
    }

    fn set_user_paused(&mut self, paused: bool) {
        self.user_paused = paused;
        self.evaluate_pause();
        if self.tray_shown {
            tray::set_tip(self.hwnd, &self.tray_tip());
        }
    }

    /// Start the settings app (it brings an already-open window forward by itself).
    fn open_settings(&self) {
        let gui = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("wallpaperd-gui.exe")));
        match gui {
            Some(exe) if exe.is_file() => {
                if let Err(e) = std::process::Command::new(&exe).spawn() {
                    log!("couldn't open the settings app: {e}");
                }
            }
            _ => log!("wallpaperd-gui.exe isn't next to wallpaperd.exe"),
        }
    }

    pub fn shutdown(&mut self) {
        if self.tray_shown {
            tray::remove(self.hwnd);
            self.tray_shown = false;
        }
        for (_, slot) in self.slots.drain() {
            if let Kind::Plugin(ps) = slot.kind {
                desktop::hide(ps.host);
                if let Some(r) = ps.proc {
                    r.stop_now();
                }
                desktop::destroy(ps.host);
                if let Some(shell) = &self.shell {
                    shell.refresh(&slot.monitor.id);
                }
            }
        }
        self.unhook();
    }

    // ---- plugin lifecycle -----------------------------------------------------------

    fn plugin_by_gen(&mut self, gen: u64) -> Option<(&Monitor, &Wallpaper, &mut PluginSlot)> {
        self.slots.values_mut().find_map(|s| match &mut s.kind {
            Kind::Plugin(p) if p.proc.as_ref().is_some_and(|r| r.gen == gen) => Some((&s.monitor, &s.wallpaper, &mut **p)),
            _ => None,
        })
    }

    fn on_plugin_event(&mut self, gen: u64, event: PluginEvent) {
        let Some((m, _, ps)) = self.plugin_by_gen(gen) else { return };
        let tag = format!("[{}#{}]", ps.info.manifest.name, m.index);
        match event {
            PluginEvent::Ready => {
                if let Some(r) = &mut ps.proc {
                    r.ready = true;
                }
                ps.error = None;
                log!("{tag} ready");
            }
            PluginEvent::Error { message } => {
                log!("{tag} error: {message}");
                ps.error = Some(message);
            }
            PluginEvent::Log { message } => log!("{tag} {message}"),
        }
    }

    fn on_plugin_exit(&mut self, gen: u64, code: Option<u32>) {
        let mut need_reapply = false;
        if let Some((m, _, ps)) = self.plugin_by_gen(gen) {
            let tag = format!("[{}#{}]", ps.info.manifest.name, m.index);
            ps.proc = None;
            let now = Instant::now();
            ps.starts.retain(|t| now.duration_since(*t) < RESTART_WINDOW);
            let code = code.map(|c| format!("{c:#x}")).unwrap_or_else(|| "?".into());
            if !desktop::alive(ps.host) {
                // Explorer took the desktop down with our host; rebuild everything.
                need_reapply = true;
            } else if ps.starts.len() >= MAX_RESTARTS {
                log!("{tag} exited (code {code}) and keeps crashing; giving up");
                ps.error.get_or_insert_with(|| format!("plugin exited with code {code}"));
                ps.retry_at = None;
            } else {
                let delay = Duration::from_secs(2 * (ps.starts.len() as u64 + 1));
                log!("{tag} exited (code {code}); restarting in {}s", delay.as_secs());
                ps.retry_at = Some(now + delay);
            }
        }
        if need_reapply {
            self.schedule_reapply(true);
        }
        self.update_timers();
    }

    fn retry_plugins(&mut self) {
        let now = Instant::now();
        for slot in self.slots.values_mut() {
            let Kind::Plugin(ps) = &mut slot.kind else { continue };
            if ps.proc.is_none() && ps.retry_at.is_some_and(|t| t <= now) {
                ps.retry_at = None;
                ps.starts.push(now);
                ps.paused = false;
                match self.spawner.spawn(&ps.info, &slot.wallpaper, ps.host, &slot.monitor) {
                    Ok(r) => ps.proc = Some(r),
                    Err(e) => ps.error = Some(e),
                }
            }
        }
        self.update_timers();
        self.evaluate_pause();
    }

    // ---- pausing ---------------------------------------------------------------------

    fn has_plugins(&self) -> bool {
        self.slots.values().any(|s| matches!(s.kind, Kind::Plugin(_)))
    }

    pub fn evaluate_pause(&mut self) {
        if !self.has_plugins() {
            return;
        }
        let g = &self.cfg.general;
        let global = self.user_paused || (g.pause_on_lock && self.locked) || (g.pause_on_battery && self.on_battery);
        let covered = if global { HashSet::new() } else { pause::covered(g.pause_when, &self.monitors) };
        for slot in self.slots.values_mut() {
            let Kind::Plugin(ps) = &mut slot.kind else { continue };
            let want = global || covered.contains(&slot.monitor.id);
            if want != ps.paused {
                if let Some(r) = &mut ps.proc {
                    r.send(if want { &HostCommand::Pause } else { &HostCommand::Resume });
                    ps.paused = want;
                }
            }
        }
    }

    // ---- timers & hooks --------------------------------------------------------------

    fn set_timer(&self, id: usize, after: Duration) {
        let ms = after.as_millis().clamp(10, u32::MAX as u128) as u32;
        unsafe {
            SetTimer(Some(self.hwnd), id, ms, None);
        }
    }

    fn kill_timer(&self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), id);
        }
    }

    /// Timers and hooks run only while something needs them: a desktop with only
    /// static images wakes the daemon for nothing at all.
    fn update_timers(&mut self) {
        let live = self.has_plugins() && self.cfg.general.pause_when != PauseWhen::Never;
        if live {
            self.set_timer(TIMER_POLL, Duration::from_secs(2));
            self.hook();
        } else {
            self.kill_timer(TIMER_POLL);
            self.unhook();
        }

        let now = Instant::now();
        let next_slide = self
            .slots
            .values()
            .filter_map(|s| match &s.kind {
                Kind::Slideshow(ss) => Some(ss.next),
                _ => None,
            })
            .min();
        match next_slide {
            Some(t) => self.set_timer(TIMER_SLIDESHOW, t.saturating_duration_since(now)),
            None => self.kill_timer(TIMER_SLIDESHOW),
        }

        let next_retry = self
            .slots
            .values()
            .filter_map(|s| match &s.kind {
                Kind::Plugin(p) => p.retry_at,
                _ => None,
            })
            .min();
        match next_retry {
            Some(t) => self.set_timer(TIMER_RETRY, t.saturating_duration_since(now)),
            None => self.kill_timer(TIMER_RETRY),
        }
    }

    fn hook(&mut self) {
        if !self.hooks.is_empty() {
            return;
        }
        unsafe {
            for (lo, hi) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)] {
                let h = SetWinEventHook(lo, hi, None, Some(crate::win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                if !h.is_invalid() {
                    self.hooks.push(h);
                }
            }
        }
    }

    fn unhook(&mut self) {
        for h in self.hooks.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }

    fn advance_slideshows(&mut self) {
        let now = Instant::now();
        if let Some(shell) = &self.shell {
            for slot in self.slots.values_mut() {
                let Kind::Slideshow(ss) = &mut slot.kind else { continue };
                if ss.next <= now + Duration::from_millis(50) {
                    ss.idx = (ss.idx + 1) % ss.files.len();
                    let f = ss.files[ss.idx].display().to_string();
                    let shown = imageconv::displayable(&f);
                    if let Err(e) = shown.and_then(|p| shell.set_image(&slot.monitor.id, &p).map_err(|e| e.to_string())) {
                        log!("slideshow: {f}: {e}");
                    }
                    self.originals.set_ours(shell, &slot.monitor.id);
                    ss.next = now + ss.interval;
                }
            }
        }
        self.update_timers();
    }

    // ---- control requests ------------------------------------------------------------

    fn handle(&mut self, req: Request) -> Response {
        match req {
            Request::Status => Response::data(&self.status()),
            Request::Plugins => Response::data(&self.registry.plugins),
            Request::Set { monitor, wallpaper } => self.cmd_set(&monitor, wallpaper),
            Request::Clear { monitor } => self.cmd_clear(&monitor),
            Request::Pause | Request::Resume => {
                self.set_user_paused(matches!(req, Request::Pause));
                Response::ok()
            }
            Request::Reload => match Config::load(&self.cfg_path) {
                Ok(cfg) => {
                    self.cfg = cfg;
                    self.registry = Registry::scan(&self.plugin_dirs);
                    self.apply_all(true);
                    Response::ok()
                }
                Err(e) => Response::err(e),
            },
            Request::Autostart { enabled } => match autostart::set(enabled) {
                Ok(()) => Response::ok(),
                Err(e) => Response::err(e),
            },
            Request::SetSettings { settings } => {
                self.cfg.general = settings;
                if let Err(e) = self.cfg.save(&self.cfg_path) {
                    return Response::err(format!("couldn't save the config: {e}"));
                }
                log!("settings changed: {:?}", self.cfg.general);
                // Re-evaluate from scratch: un-pause everything the new rules no longer cover.
                self.evaluate_pause();
                self.update_timers();
                self.update_tray(false);
                Response::ok()
            }
            Request::Quit => {
                self.quit = true;
                Response::ok()
            }
        }
    }

    /// `None` = all monitors.
    fn select(&mut self, sel: &str) -> Result<Option<Monitor>, String> {
        if self.monitors.is_empty() {
            self.monitors = self.shell.as_ref().map(|s| s.monitors()).unwrap_or_default();
        }
        let sel = sel.trim();
        if sel.is_empty() || sel.eq_ignore_ascii_case("all") || sel == "*" {
            return Ok(None);
        }
        let found = match sel.parse::<usize>() {
            Ok(i) => self.monitors.get(i),
            Err(_) => self.monitors.iter().find(|m| m.id.eq_ignore_ascii_case(sel)),
        };
        found.cloned().map(Some).ok_or_else(|| {
            format!("no monitor '{sel}' (there are {}: 0..{})", self.monitors.len(), self.monitors.len().saturating_sub(1))
        })
    }

    fn cmd_set(&mut self, sel: &str, wp: Wallpaper) -> Response {
        if wp.source.trim().is_empty() {
            return Response::err("source is empty");
        }
        let target = match self.select(sel) {
            Ok(t) => t,
            Err(e) => return Response::err(e),
        };
        if let Err(e) = self.resolve(&wp) {
            return Response::err(e);
        }
        match &target {
            None => {
                self.cfg.wallpapers.clear();
                self.cfg.wallpapers.insert("all".into(), wp);
            }
            Some(m) => {
                self.cfg.wallpapers.remove(&m.index.to_string());
                self.cfg.wallpapers.insert(m.id.clone(), wp);
            }
        }
        self.commit(target)
    }

    fn cmd_clear(&mut self, sel: &str) -> Response {
        let target = match self.select(sel) {
            Ok(t) => t,
            Err(e) => return Response::err(e),
        };
        match &target {
            None => self.cfg.wallpapers.clear(),
            Some(m) => {
                // Turn "all" into explicit entries for the other monitors, so that
                // clearing one monitor doesn't fall back to "all".
                if let Some(all) = self.cfg.wallpapers.remove("all") {
                    for other in &self.monitors {
                        if other.id != m.id && self.cfg.wallpaper_for(&other.id, other.index).is_none() {
                            self.cfg.wallpapers.insert(other.id.clone(), all.clone());
                        }
                    }
                }
                self.cfg.wallpapers.remove(&m.id);
                self.cfg.wallpapers.remove(&m.index.to_string());
            }
        }
        self.commit(target)
    }

    fn commit(&mut self, target: Option<Monitor>) -> Response {
        if let Err(e) = self.cfg.save(&self.cfg_path) {
            log!("saving config failed: {e}");
        }
        self.apply_all(false);
        let failed: Vec<String> = self
            .slots
            .values()
            .filter(|s| target.as_ref().is_none_or(|t| t.id == s.monitor.id))
            .filter_map(|s| match &s.kind {
                Kind::Failed(e) => Some(format!("monitor {}: {e}", s.monitor.index)),
                _ => None,
            })
            .collect();
        if failed.is_empty() {
            Response::ok()
        } else {
            Response::err(failed.join("; "))
        }
    }

    fn status(&self) -> Status {
        let monitors = self
            .monitors
            .iter()
            .map(|m| {
                let slot = self.slots.get(&m.id);
                let (kind, state) = match slot.map(|s| &s.kind) {
                    None => ("none".to_string(), "idle".to_string()),
                    Some(Kind::Image) => ("image".into(), "idle".into()),
                    Some(Kind::Color) => ("color".into(), "idle".into()),
                    Some(Kind::Slideshow(_)) => ("slideshow".into(), "running".into()),
                    Some(Kind::Failed(e)) => ("none".into(), format!("error: {e}")),
                    Some(Kind::Plugin(p)) => {
                        let state = if let Some(e) = &p.error {
                            format!("error: {e}")
                        } else if p.proc.is_none() {
                            if p.retry_at.is_some() { "restarting".into() } else { "stopped".into() }
                        } else if p.paused {
                            "paused".into()
                        } else if !p.proc.as_ref().is_some_and(|r| r.ready) {
                            "starting".into()
                        } else {
                            "running".into()
                        };
                        (format!("plugin:{}", p.info.manifest.name), state)
                    }
                };
                MonitorStatus {
                    index: m.index,
                    id: m.id.clone(),
                    x: m.rect.left,
                    y: m.rect.top,
                    width: m.rect.right - m.rect.left,
                    height: m.rect.bottom - m.rect.top,
                    wallpaper: slot.map(|s| s.wallpaper.clone()),
                    kind,
                    state,
                }
            })
            .collect();
        Status {
            version: env!("CARGO_PKG_VERSION").into(),
            paused: self.user_paused,
            autostart: autostart::is_enabled(),
            config_path: self.cfg_path.display().to_string(),
            plugin_dirs: self.plugin_dirs.iter().map(|d| d.display().to_string()).collect(),
            monitors,
            settings: self.cfg.general.clone(),
        }
    }
}

/// Give back pages the daemon touched while (re)applying wallpapers; it touches almost
/// nothing while idle. Windows brings them back on demand.
pub fn trim_memory() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn opt_flag(wp: &Wallpaper, key: &str, default: bool) -> bool {
    wp.options
        .get(key)
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"))
        .unwrap_or(default)
}

fn url_scheme(s: &str) -> Option<String> {
    let (scheme, _) = s.split_once("://")?;
    (scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)))
        .then(|| scheme.to_ascii_lowercase())
}

/// The host and the file extension of a URL's path, both lowercase.
/// `https://www.youtube.com/watch?v=x` gives `(Some("www.youtube.com"), None)`.
fn url_host_and_ext(url: &str) -> (Option<String>, Option<String>) {
    let Some((_, rest)) = url.split_once("://") else { return (None, None) };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("");
    let host = (!host.is_empty()).then(|| host.to_ascii_lowercase());
    let file = path.rsplit('/').next().unwrap_or("");
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).filter(|e| !e.is_empty() && e.len() <= 5);
    (host, ext)
}

fn list_images(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if recursive {
                list_images(&p, true, out);
            }
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        {
            out.push(p);
        }
    }
}

fn shuffle<T>(v: &mut [T]) {
    // xorshift seeded from the clock; good enough for a slideshow.
    let mut x = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}
