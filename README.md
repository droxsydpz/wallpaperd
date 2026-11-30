<p align="center"><img src="assets/icon.svg" width="96" alt="wallpaperd icon"></p>

<h1 align="center">wallpaperd</h1>

<p align="center">Live wallpapers for Windows 10 and 11 that don't cost you anything when you're not looking at them.</p>

I wanted moving wallpapers on Windows without a heavy app eating my CPU in the background, so I
made wallpaperd. It puts pictures, slideshows, plain colours, videos, web pages and interactive
wallpapers on your desktop, right behind the icons, with something different on each monitor if you
like.

It stays out of your way. Pictures are handed to Windows, so they cost nothing at all. Videos and
web pages are only running while they're actually on screen: maximize a window over one, lock your
PC or unplug your laptop, and it takes a break until you're back.

There's a settings app for picking wallpapers with your mouse, a command-line tool if you prefer a
terminal, and a simple plugin system if you want to invent your own kind of wallpaper.

Feel free to hit me up on Discord at **soundscap3** if you have questions, need help, or want to leave a suggestion.

## Install

1. Download `wallpaperd-windows-x64.zip` from the [latest release](../../releases/latest).
2. Unzip it somewhere permanent, for example `%LOCALAPPDATA%\Programs\wallpaperd`.
3. Run `wallpaperd-gui.exe`, click **Start wallpaperd**, and turn on **Start with Windows** under
   **Behavior** if you want it running after every sign-in.

For video wallpapers, also install [mpv](https://mpv.io): `winget install shinchiro.mpv`.
Web wallpapers use WebView2, which comes with Windows 11 (on Windows 10, install the
[WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if it's missing).

To uninstall, turn off **Start with Windows**, stop wallpaperd, and delete the folder.

## Using it

**The app.** Pick a display, then choose a picture, a folder (slideshow), a video, a web page or a
colour. You can also browse your folders under **Library**, or drop a file onto the window. Options
such as fit, slideshow timing and video sound appear under the display you picked.

**The command line.** Everything the app does is also available from a terminal:

```powershell
wallpaperctl set C:\Pictures\mountain.jpg          # a picture on every monitor
wallpaperctl set C:\Pictures\Wallpapers -m 0       # slideshow on the first monitor
wallpaperctl set C:\Videos\rain.mp4 -m 1           # video on the second monitor
wallpaperctl set https://example.com -m 1          # a web page
wallpaperctl status                                # what's on each monitor
wallpaperctl help                                  # everything else
```

Live wallpapers pause by themselves when a window is maximized over them, when the PC is locked
and when it's on battery. You can change that under **Behavior**.

## Building from source

You'll need Rust (the stable MSVC toolchain) and the Visual Studio Build Tools. Then run:

```powershell
.\package.ps1          # builds everything into .\dist, ready to run
```

## What's in the box

| File | What it does | Size |
|---|---|---|
| `wallpaperd.exe` | Runs quietly in the background. No window, no tray icon, about 2 MB of memory. | ~0.9 MB |
| `wallpaperd-gui.exe` | The settings app. Close it whenever you like; your wallpapers keep going. | ~0.8 MB |
| `wallpaperctl.exe` | The same controls, for the terminal. | ~0.4 MB |
| `plugins\video` | Videos and animated GIFs, played by [mpv](https://mpv.io). | ~0.3 MB |
| `plugins\web` | Web pages and interactive wallpapers, drawn with WebView2. | ~0.5 MB |

If video wallpapers don't play, wallpaperd probably can't find mpv. It looks next to the plugin,
on your `PATH`, and wherever winget, scoop or chocolatey usually put it. If yours lives somewhere
else, tell it with `-o mpv_path=C:\path\to\mpv.exe`.

## How light is it?

I measured everything on one 1080p monitor, counting every process involved (wallpaperd, the
plugin, and mpv or WebView2), on a Windows 11 PC with a 239 Hz display:

| Wallpaper | CPU (share of one core) | Memory | While paused |
|---|---|---|---|
| Picture, slideshow or colour | 0% | ~2 MB | |
| 1080p video (muted) | ~4% | ~150 MB | 0% CPU |
| Interactive example (`examples/particles`) | ~18% | ~200 MB | ~0% CPU, ~150 MB |
| A Wikipedia article | ~20% | ~250 MB | ~0% CPU, ~215 MB |

A few things keep those numbers down:

- Pictures are handed straight to Windows, so wallpaperd has nothing left to do once they're set.
- Plugins run at a lower priority, so your games and apps always come first.
- Videos are decoded on the GPU, and a muted video skips its audio entirely.
- Web wallpapers are held to 60 frames per second (`-o fps=0` lifts the cap), which makes a big
  difference on fast monitors. When paused, the page is frozen and gives memory back.
- Anything live takes a break when it's covered, when you lock the PC and when you're on battery.

Web pages with their own CSS animations still redraw at your monitor's full refresh rate, because
WebView2 doesn't offer a way to slow that down. That's most of the Wikipedia number above: it's one
little pulsing dot.

## Settings file

Everything you change in the app or with `wallpaperctl` is saved to
`%APPDATA%\wallpaperd\config.toml`. You can edit it by hand too; run `wallpaperctl reload` afterwards.

```toml
[general]
pause_when = "maximized"   # never, fullscreen, maximized or focused
pause_on_battery = true
pause_on_lock = true

[wallpapers.all]           # every monitor
source = 'C:\Pictures\mountain.jpg'
fit = "fill"

[wallpapers."1"]           # just the second monitor
source = 'C:\Videos\rain.mp4'
options = { mute = "true" }
```

One thing to know: Windows only has one fit setting (fill, fit, center and so on) for pictures,
shared by every monitor. If two monitors show pictures with different fits, whichever was set last
wins. Videos and web pages fit each monitor separately.

If something isn't working, the log at `%LOCALAPPDATA%\wallpaperd\wallpaperd.log` usually says
why. `wallpaperctl log` and the **Activity** page show it too.

## Making your own wallpaper type

Want shaders, a weather display, a game? Write a plugin. A plugin is just a folder with a
`plugin.toml` and a program in it. wallpaperd looks for plugin folders in three places:

1. `plugins\` next to `wallpaperd.exe`
2. `%APPDATA%\wallpaperd\plugins\`
3. any folders you list in the `WALLPAPERD_PLUGIN_PATH` environment variable

```toml
name = "shader"
version = "0.1.0"
description = "GLSL shader wallpapers"
exec = "wp-shader.exe"      # your program, relative to this folder
extensions = ["glsl", "frag"]
schemes = []                # URL schemes you want, e.g. ["http", "https"]
# protocol = "none"         # for programs that just draw into a window and can't pause
```

When someone picks a `.glsl` file, wallpaperd makes a window behind the desktop icons on that
monitor and starts your program like this:

```
wp-shader.exe --hwnd <window> --width <px> --height <px> --source <file or URL> --monitor <number>
```

Draw into that window (or a child of it) and keep your message loop running. Then:

- Any options the user set arrive as JSON in the `WALLPAPERD_OPTIONS` environment variable.
- wallpaperd talks to you on **stdin**, one JSON message per line: `{"cmd":"pause"}`,
  `{"cmd":"resume"}`, `{"cmd":"resize","width":..,"height":..}` and `{"cmd":"shutdown"}`.
  Exit on `shutdown`, or when stdin closes.
- You can reply on **stdout**: `{"event":"ready"}`, `{"event":"error","message":".."}` or
  `{"event":"log","message":".."}`.
- Anything you print to **stderr** ends up in the log.

Writing it in Rust? The `wp_protocol::plugin` module does the plumbing for you, and
[plugins/video](plugins/video) is a short, complete example.

Web wallpapers can listen for `wallpaperd:pause` and `wallpaperd:resume` on `document` to stop
and start their own animations.

## Finding your way around

```
crates/daemon     wallpaperd, the background program
crates/gui        the settings app (its page lives in crates/gui/ui)
crates/ctl        wallpaperctl
crates/protocol   what everything uses to talk to each other, plus helpers for plugins
plugins/video     the video plugin
plugins/web       the web plugin
examples/         a sample interactive wallpaper
assets/           the icon
```

## License

Use it however you like under either the [MIT license](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), whichever suits you.
