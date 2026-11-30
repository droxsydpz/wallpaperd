<p align="center"><img src="assets/icon.svg" width="96" alt="wallpaperd icon"></p>

<h1 align="center">wallpaperd</h1>

<p align="center">Live wallpapers for Windows 10 and 11, without the background overhead.</p>

wallpaperd puts pictures, slideshows, solid colours, videos, web pages and interactive wallpapers
on the Windows desktop, behind the icons. Each monitor can show something different.

The program that does this runs in the background and is very small. Pictures and colours are
handed to Windows, which draws them at no ongoing cost. Videos and web pages are drawn by plugins
that only run while one of their wallpapers is on screen, and they pause automatically when a
window covers them, when the PC is locked or when a laptop is running on battery.

Wallpapers can be chosen in the settings app, from the command line, or by editing a settings
file. New kinds of wallpaper can be added by writing a plugin.

Feel free to hit me up on Discord at **soundscap3** if you have questions, need help, or want to leave a suggestion.

## Contents

- [Requirements](#requirements)
- [Installing](#installing)
- [Using the settings app](#using-the-settings-app)
- [Using the command line](#using-the-command-line)
- [Wallpaper types and options](#wallpaper-types-and-options)
- [Pausing and performance](#pausing-and-performance)
- [Settings file and other locations](#settings-file-and-other-locations)
- [Troubleshooting](#troubleshooting)
- [Building from source](#building-from-source)
- [Writing a plugin](#writing-a-plugin)
- [Project layout](#project-layout)
- [License](#license)

## Requirements

- Windows 10 or 11, 64-bit.
- For web wallpapers and the settings app, the Microsoft WebView2 runtime. Windows 11 includes it.
  Windows 10 may need it installed.
- For video wallpapers, the free mpv player.

Both are included in the release download, in the `dependencies` folder, and can be installed with
one double-click (see below). Pictures, slideshows and colours need neither.

## Installing

1. Download `wallpaperd-windows-x64.zip` from the [latest release](../../releases/latest).
2. Unzip it to a folder that will stay put, such as `%LOCALAPPDATA%\Programs\wallpaperd`.
   wallpaperd runs from that folder, so it shouldn't be left in Downloads and deleted later.
3. Open the `dependencies` folder and double-click `install-dependencies.cmd`. It installs the
   WebView2 runtime if it's missing and unpacks mpv into `plugins\video\mpv`. Anything already
   installed is skipped. This step can be skipped entirely if only pictures will be used.
4. Run `wallpaperd-gui.exe` and click **Start wallpaperd**.
5. To have wallpaperd start automatically after signing in, open **Behavior** and turn on
   **Start with Windows**.

The `dependencies` folder also has a `README.txt` that explains where each installer comes from,
along with the checksums used to verify them. mpv installed some other way, for example with
`winget install shinchiro.mpv`, works just as well.

### Updating

Close the settings app, stop wallpaperd (**Behavior** > **Stop**, or `wallpaperctl quit`), replace
the files in the install folder with the ones from the new release, and start it again. Settings are
stored separately and carry over.

### Uninstalling

1. On the **Displays** page, select **All displays** and click **Remove** (or run
   `wallpaperctl clear`). This puts back the wallpaper Windows showed before wallpaperd.
2. Turn off **Start with Windows** under **Behavior** (or run `wallpaperctl autostart off`).
3. Stop wallpaperd with **Behavior** > **Stop** (or `wallpaperctl quit`).
4. Delete the install folder.
5. To remove settings and logs as well, delete `%APPDATA%\wallpaperd` and `%LOCALAPPDATA%\wallpaperd`.

If step 1 is skipped, Windows keeps showing the last picture or colour wallpaperd set, which can be
changed in Windows Settings as usual.

## Using the settings app

`wallpaperd-gui.exe` is a separate program from wallpaperd itself. Closing it has no effect on the
wallpapers, and it only uses memory while it's open. Its pages are listed down the left side, and
Ctrl+1 to Ctrl+6 switch between them.

**Displays** shows the monitors in their real arrangement, each with a preview of its current
wallpaper. Clicking a monitor selects it, and **All displays** selects every monitor at once. The
buttons on the right set a wallpaper for the selection:

- **File** opens a picture, video or HTML file.
- **Slideshow** uses a folder of pictures.
- **Web page** takes a web address, a local HTML file, or a folder containing `index.html`.
- **Solid color** offers a palette of common colours plus a picker and a box for hex codes.

A file can also be dragged from Explorer and dropped anywhere on the window. Below the preview, the
**Options** section shows settings for whatever is selected, such as fit for pictures, the
interval and shuffle for slideshows, sound, volume and speed for videos, and mouse interaction for
web pages. An **Advanced** section allows choosing the handler manually and editing raw options.

**Library** browses folders as a grid of thumbnails, including videos. Pictures, Videos, the
built-in Windows wallpapers and the bundled examples are listed by default, and **Add folder**
adds more. Clicking a thumbnail applies it to the display chosen in **Apply to**. Hovering a
folder shows a **Slideshow** button, and folders full of pictures get a **Use folder as slideshow**
button at the top.

**Behavior** controls when live wallpapers pause, whether wallpaperd starts with Windows, and has
buttons to reload the settings file, restart wallpaperd or stop it.

**Appearance** changes how the settings app looks without affecting the Windows theme. It can
follow Windows or stay light or dark, use the Windows accent colour or any other colour (from a
palette or a hex code), and turn the translucent Mica background on or off.

**Plugins** lists the installed plugins, the file types each one handles, and the folders where
new plugins can be added. **Activity** shows wallpaperd's log.

## Using the command line

`wallpaperctl.exe` controls wallpaperd from a terminal or a script. Running it with no arguments, or
with `help`, prints a summary.

```powershell
wallpaperctl start                                   # start wallpaperd if it isn't running
wallpaperctl set C:\Pictures\mountain.jpg            # a picture on every monitor
wallpaperctl set C:\Pictures\mountain.jpg -f fit     # ...letterboxed instead of cropped
wallpaperctl set C:\Pictures\Wallpapers -m 0         # a slideshow on the first monitor
wallpaperctl set C:\Pictures\Wallpapers -m 0 -o interval=300 -o shuffle=true
wallpaperctl set '#1e1e2e' -m 2                      # a solid colour on the third monitor
wallpaperctl set C:\Videos\rain.mp4 -m 1             # a video on the second monitor
wallpaperctl set https://example.com -m 1            # a web page
wallpaperctl clear -m 1                              # remove the second monitor's wallpaper
wallpaperctl status                                  # what each monitor is showing
wallpaperctl pause                                   # pause every live wallpaper (resume to undo)
wallpaperctl autostart on                            # start with Windows
wallpaperctl log -n 50                               # the last 50 lines of the log
```

| Command | What it does |
|---|---|
| `set <source>` | Shows a picture, folder, colour, video, web address or HTML file. |
| `clear` | Removes a wallpaper and puts back what Windows showed before. |
| `status` | Lists each monitor with its wallpaper and state. `--json` gives machine-readable output. |
| `plugins` | Lists installed plugins and the file types they handle. |
| `pause`, `resume` | Pauses or resumes all live wallpapers, regardless of the automatic rules. |
| `reload` | Re-reads the settings file and looks for new plugins. |
| `start`, `quit` | Starts or stops wallpaperd. |
| `autostart on`, `autostart off` | Turns starting with Windows on or off. |
| `log` | Prints the end of the log. `-n` sets the number of lines. |

Options for `set` and `clear`:

| Option | Meaning |
|---|---|
| `-m`, `--monitor` | Which monitor. A number (`0` is the first), `all` (the default), or the device name from `status`. |
| `-f`, `--fit` | How a picture fills the screen: `fill`, `fit`, `stretch`, `center`, `tile` or `span`. |
| `-o`, `--option` | A `key=value` setting for the wallpaper type. Can be repeated. |
| `-p`, `--plugin` | Chooses the handler manually: `image`, `slideshow`, `color`, or a plugin name. |

## Wallpaper types and options

wallpaperd decides how to show something from what it is. A path ending in a picture extension is
a picture, a folder is a slideshow (or a web wallpaper if it contains `index.html`), a value like
`#1e1e2e` is a colour, and anything else goes to the plugin that claims its file extension or web
address.

**Pictures** support JPG, PNG, BMP, TIFF, WebP, HEIC, AVIF and JFIF. Windows draws them, so they
use no memory or CPU in wallpaperd after being set.

Pictures, slideshows and colours replace the Windows wallpaper on that monitor. wallpaperd
remembers what Windows showed before and puts it back when the wallpaper is removed or replaced by a
video or web page. If the wallpaper is changed in Windows Settings in the meantime, that choice is
kept instead.

**Slideshows** cycle through the pictures in a folder.

| Option | Default | Meaning |
|---|---|---|
| `interval` | `600` | Seconds between pictures (at least 5). |
| `shuffle` | `false` | Random order instead of alphabetical. |
| `recursive` | `false` | Include pictures in subfolders. |

**Solid colours** take a hex code such as `#1e1e2e`.

**Videos** (MP4, MKV, WebM, MOV, AVI, WMV, animated GIF and more) loop silently by default and are
decoded on the graphics card.

| Option | Default | Meaning |
|---|---|---|
| `mute` | `true` | Set to `false` to play the video's sound. |
| `volume` | `50` | Volume from 0 to 100 when sound is on. |
| `speed` | `1.0` | Playback speed. |
| `fit` | `fill` | `fill` crops to cover the screen, `fit` shows the whole video, `stretch` distorts it to fit. |
| `hwdec` | `auto-safe` | mpv's hardware decoding mode. |
| `mpv_path` | | Full path to `mpv.exe`, if it isn't found automatically. |
| `mpv_args` | | Extra mpv arguments, separated by spaces. |

**Web wallpapers** can be any `http://` or `https://` address, an HTML file, or a folder with an
`index.html`. While the mouse is over an empty part of the desktop, the page receives mouse
movement and clicks, so interactive wallpapers work.

| Option | Default | Meaning |
|---|---|---|
| `interactive` | `true` | Pass mouse input to the page. |
| `mute` | `false` | Silence the page. |
| `fps` | `60` | Highest frame rate for page animations. `0` removes the limit. |

The `examples\particles` folder contains a small interactive wallpaper to try.

## Pausing and performance

Live wallpapers (videos and web pages) pause automatically. Under **Behavior**, or with
`pause_when` in the settings file, the rule can be set to one of these:

| Setting | Pauses when |
|---|---|
| `never` | Never. |
| `fullscreen` | A fullscreen app such as a game or video player is on that monitor. |
| `maximized` (default) | Any maximized or fullscreen window is on that monitor. |
| `focused` | Any app has focus on that monitor, so the wallpaper only plays while the desktop is in use. |

They also pause while the PC is locked and while running on battery. Both can be turned off.

A paused video simply stops. A paused web page is frozen and asked to release memory. Plugins run
at below-normal priority, so games and other apps always get the processor first.

These measurements were taken on one 1080p monitor, counting every process involved (wallpaperd,
the plugin, and mpv or WebView2), on a Windows 11 PC with a 239 Hz display:

| Wallpaper | CPU (share of one core) | Memory | While paused |
|---|---|---|---|
| Picture, slideshow or colour | 0% | about 2 MB | |
| 1080p video, muted | about 4% | about 150 MB | 0% CPU |
| Interactive example | about 18% | about 200 MB | close to 0% CPU, about 150 MB |
| A Wikipedia article | about 20% | about 250 MB | close to 0% CPU, about 215 MB |

Web pages are limited to 60 frames per second, which matters most on 144 Hz and faster monitors.
That limit covers animations driven by JavaScript. Animations written in CSS still run at the
monitor's full refresh rate, because WebView2 offers no way to slow them down. Most of the
Wikipedia figure above comes from a single small pulsing dot on the page.

## Settings file and other locations

| What | Where |
|---|---|
| Settings | `%APPDATA%\wallpaperd\config.toml` |
| Log | `%LOCALAPPDATA%\wallpaperd\wallpaperd.log` (cleared when it grows past 1 MB) |
| Extra plugins | `%APPDATA%\wallpaperd\plugins\` |
| Start with Windows | A `wallpaperd` entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` |

The settings app and `wallpaperctl` save every change to the settings file. It can also be edited
by hand, followed by `wallpaperctl reload`. Comments in the file are not kept when it's saved.

```toml
[general]
pause_when = "maximized"   # never, fullscreen, maximized or focused
pause_on_battery = true
pause_on_lock = true

[wallpapers.all]           # every monitor
source = 'C:\Pictures\mountain.jpg'
fit = "fill"

[wallpapers."1"]           # the second monitor only; this takes priority over "all"
source = 'C:\Videos\rain.mp4'
options = { mute = "true" }
```

Windows has a single fit setting for pictures, shared by all monitors. If two monitors show pictures
with different fits, the one set last applies to both. Videos and web pages fit each monitor
separately.

## Troubleshooting

**A video shows a black screen or an error.** wallpaperd can't find mpv. Run
`dependencies\install-dependencies.cmd`, install mpv with `winget install shinchiro.mpv`, or set the
`mpv_path` option. The error appears on the **Displays** page and in the log.

**Web wallpapers or the settings app don't open.** The WebView2 runtime is missing. Run
`dependencies\install-dependencies.cmd` or install it from Microsoft's
[WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/).

**A live wallpaper isn't moving.** It's probably paused. The **Displays** page shows "Paused" on that
monitor. Check the rule under **Behavior**, and whether the PC is on battery.

**The wallpaper disappeared after Explorer restarted.** wallpaperd notices Explorer restarting and
puts everything back within a couple of seconds. If it doesn't, run `wallpaperctl reload`.

**Something else.** The log (**Activity** page, or `wallpaperctl log`) usually explains what went
wrong.

## Building from source

Building needs:

- Rust, stable, with the MSVC toolchain (`rustup default stable-msvc`).
- Visual Studio Build Tools with the "Desktop development with C++" workload, which includes the
  Windows SDK.

```powershell
.\package.ps1                  # builds everything into .\dist
.\package.ps1 -Dependencies    # the same, plus the dependencies folder used in releases
```

`-Dependencies` downloads mpv and the WebView2 installer from their official sources and refuses
to use them if the mpv checksum doesn't match or the WebView2 installer isn't signed by Microsoft.
The downloads are never committed to the repository. The programs are built with the C runtime
linked in, so the Visual C++ Redistributable isn't needed.

To change the icon, edit `assets\icon.svg` and the matching shapes in `assets\make-icon.ps1`, then
run that script to regenerate `assets\icon.ico`.

## Writing a plugin

A plugin is a folder containing a `plugin.toml` file and a program. wallpaperd looks for plugin
folders in three places, and a plugin found later replaces one with the same name found earlier:

1. `plugins\` next to `wallpaperd.exe`
2. `%APPDATA%\wallpaperd\plugins\`
3. any folders listed in the `WALLPAPERD_PLUGIN_PATH` environment variable, separated by `;`

```toml
name = "shader"
version = "0.1.0"
description = "GLSL shader wallpapers"
exec = "wp-shader.exe"      # the program, relative to this folder
extensions = ["glsl", "frag"]
schemes = []                # web address schemes to handle, such as ["http", "https"]
# protocol = "none"         # for programs that only draw into a window and can't pause
```

When a wallpaper uses the plugin, wallpaperd creates a window behind the desktop icons on that
monitor and starts the program like this:

```
wp-shader.exe --hwnd <window> --width <px> --height <px> --source <file or address> --monitor <number>
```

The program should draw into that window (or a child window of it) and keep its message loop
running. Communication works like this:

- The wallpaper's options arrive as a JSON object in the `WALLPAPERD_OPTIONS` environment variable.
- wallpaperd sends commands on standard input, one JSON object per line: `{"cmd":"pause"}`,
  `{"cmd":"resume"}`, `{"cmd":"resize","width":..,"height":..}` and `{"cmd":"shutdown"}`. The
  program should exit after `shutdown`, or when standard input closes.
- The program can report back on standard output with `{"event":"ready"}`,
  `{"event":"error","message":".."}` or `{"event":"log","message":".."}`.
- Anything written to standard error goes into the log.

If a plugin crashes, wallpaperd restarts it a few times before giving up. Plugins are also closed
automatically if wallpaperd itself exits.

Plugins written in Rust can use the helpers in `wp_protocol::plugin`, which handle the arguments,
options and messages. [plugins/video](plugins/video) is a short, complete example.

Web wallpapers can listen for `wallpaperd:pause` and `wallpaperd:resume` events on `document` to
stop and restart their own animations.

## Project layout

```
crates/daemon     wallpaperd, the background program
crates/gui        the settings app; its interface is in crates/gui/ui
crates/ctl        wallpaperctl
crates/protocol   the messages shared by all of the above, plus plugin helpers
plugins/video     the video plugin (uses mpv)
plugins/web       the web plugin (uses WebView2)
examples/         a sample interactive wallpaper
packaging/        the dependencies folder and the script that downloads it
assets/           the icon
```

## License

wallpaperd is available under either the [MIT license](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at the user's choice.

The bundled mpv and WebView2 installers keep their own licenses, described in
`dependencies\README.txt`.
