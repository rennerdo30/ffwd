//! The window: winit for events, softbuffer for damage-only CPU presents.
//! No frame loop: the event loop waits, and a redraw is requested only when
//! the UI recorded damage.

use crate::platform;
use crate::ui::SinkFactory;
use crate::ui::{Chrome, Key, Ui, WinAction, load_fonts};
use crate::work::{self, Msg, Sink};
use crate::{Args, trace};
use ffwd_render::{Canvas, TextEngine};
use softbuffer::{Context, Surface};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

pub enum UserEvent {
    /// A loader message for the tab with this id (0: not tab-specific).
    Msg(u64, Msg),
    SmokeTimeout,
    /// The Windows frame changed the maximise button or window state.
    #[cfg_attr(not(windows), allow(dead_code))]
    Frame,
    UpdateFound(Result<crate::update::Outcome, String>),
    /// The font thread is done: build the UI and paint it (FF-8).
    FontsReady,
    UpdateFinished(Result<(), String>),
}

struct Loaded {
    te: TextEngine,
    fonts: crate::ui::Fonts,
    settings: crate::settings::Settings,
    state: crate::settings::Settings,
}

struct Gfx {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
    hwnd: isize,
}

struct App {
    t0: Instant,
    smoke: bool,
    ui: Option<Ui>,
    /// The cursor last given to the window (set only when it changes).
    shown_cursor: crate::ui::Cursor,
    font_thread: Option<std::thread::JoinHandle<Option<Loaded>>>,
    /// The window is up (with a chrome-only frame) and waits for fonts:
    /// whether the Windows 11 frame hook is installed.
    waiting_fonts: Option<bool>,
    sinks: SinkFactory,
    pending: Vec<(u64, Msg)>,
    /// The repository given on the command line, already loading as tab 1.
    first: Option<std::path::PathBuf>,
    title: String,
    gfx: Option<Gfx>,
    size: (usize, usize),
    /// Saved logical size and maximized flag read from `state.toml` before window creation.
    saved_size: Option<(f64, f64)>,
    saved_maximized: bool,
    /// Last non-maximized logical window size, persisted on exit.
    normal_size: Option<(u32, u32)>,
    was_maximized: bool,
    mods: ModifiersState,
    cursor: (i32, i32),
    exit_code: i32,
    smoke_reported: bool,
    proxy: EventLoopProxy<UserEvent>,
    title_sent: Option<crate::ui::TitleGeometry>,
    update_offer: Option<ffwd_update::Candidate>,
    updates_started: bool,
    update_installing: bool,
    updates_forced: bool,
}

pub fn run(args: &Args, t0: Instant) -> i32 {
    let smoke = args.smoke;
    // Read `state.toml` off the UI thread concurrently with EventLoop creation
    // so saved window geometry is ready before `resumed()` without blocking.
    let state_thread = std::thread::spawn(move || {
        if smoke { crate::settings::Settings::parse("") } else { crate::settings::Settings::load_state() }
    });
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("ffwd: cannot open a window: {e}");
            return 1;
        }
    };
    trace(t0, "event loop built");
    let state = state_thread.join().unwrap_or_else(|_| crate::settings::Settings::parse(""));
    let (saved_size, saved_maximized) = saved_window_geometry(&state);
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = Arc::new(Mutex::new(event_loop.create_proxy()));
    let sinks: SinkFactory = Arc::new(move |id| {
        let proxy = proxy.clone();
        let sink: Sink = Arc::new(move |m| {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Msg(id, m));
            }
        });
        sink
    });
    // Git work for the repository on the command line starts before the
    // window exists: first frame first, data behind it. Saved tabs load
    // when they are activated.
    // The git binary is chosen first (a setting may name one), on the
    // same small thread, so the UI thread reads no files.
    {
        let (repo, sink) = (args.repo.clone(), sinks(1));
        std::thread::spawn(move || {
            crate::settings::Settings::choose_git();
            if let Some(repo) = repo {
                work::start(repo, &sink);
            }
        });
    }
    if args.smoke {
        let p = Mutex::new(event_loop.create_proxy());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            if let Ok(p) = p.lock() {
                let _ = p.send_event(UserEvent::SmokeTimeout);
            }
        });
    }
    let fonts_proxy = Mutex::new(event_loop.create_proxy());
    let font_thread = Some(std::thread::spawn(move || {
        // Wakes the event loop when the window is already up without the
        // fonts; on drop, so a panicking worker still ends the wait (the
        // join then reports it).
        struct Wake(Mutex<EventLoopProxy<UserEvent>>);
        impl Drop for Wake {
            fn drop(&mut self) {
                if let Ok(p) = self.0.lock() {
                    let _ = p.send_event(UserEvent::FontsReady);
                }
            }
        }
        let _wake = Wake(fonts_proxy);
        let mut te = TextEngine::new();
        // Settings are read here too, so file I/O stays off the UI thread.
        let settings = crate::settings::Settings::load();
        crate::settings::Settings::choose_git();
        let f = load_fonts(&mut te).map(|fonts| Loaded { te, fonts, settings, state });
        trace(t0, "fonts parsed (worker)");
        f
    }));
    let mut app = App {
        t0,
        smoke: args.smoke,
        ui: None,
        shown_cursor: crate::ui::Cursor::Default,
        font_thread,
        waiting_fonts: None,
        sinks,
        pending: Vec::new(),
        first: args.repo.clone(),
        title: String::new(),
        gfx: None,
        size: (0, 0),
        saved_size,
        saved_maximized,
        normal_size: saved_size.map(|(w, h)| (w.round() as u32, h.round() as u32)),
        was_maximized: saved_maximized,
        mods: ModifiersState::empty(),
        cursor: (0, 0),
        exit_code: 0,
        smoke_reported: false,
        proxy: event_loop.create_proxy(),
        title_sent: None,
        update_offer: None,
        updates_started: false,
        update_installing: false,
        updates_forced: false,
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("ffwd: event loop failed: {e}");
        return 1;
    }
    if !smoke {
        app.persist_window_geometry();
    }
    app.exit_code
}

impl App {
    /// Shows the cursor the UI asks for (pointer on buttons, I-beam on
    /// fields), touching the window only when it changes.
    fn sync_cursor(&mut self) {
        let Some(want) = self.ui.as_ref().map(|u| u.cursor()) else { return };
        if want == self.shown_cursor {
            return;
        }
        if let Some(g) = &self.gfx {
            use winit::window::CursorIcon;
            g.window.set_cursor(match want {
                crate::ui::Cursor::Default => CursorIcon::Default,
                crate::ui::Cursor::Pointer => CursorIcon::Pointer,
                crate::ui::Cursor::Text => CursorIcon::Text,
                crate::ui::Cursor::ColResize => CursorIcon::ColResize,
                crate::ui::Cursor::RowResize => CursorIcon::RowResize,
            });
            self.shown_cursor = want;
        }
    }

    fn request(&self) {
        if let (Some(g), Some(ui)) = (&self.gfx, &self.ui)
            && !ui.damage.is_empty()
        {
            g.window.request_redraw();
        }
    }

    fn render(&mut self) {
        let (Some(gfx), Some(ui)) = (&mut self.gfx, &mut self.ui) else { return };
        let (w, h) = self.size;
        if w == 0 || h == 0 || ui.damage.is_empty() && ui.stats.presents > 0 {
            return;
        }
        let Ok(mut buf) = gfx.surface.buffer_mut() else { return };
        let force = buf.age() == 0;
        let mut cv = Canvas::new(&mut buf[..], w, h);
        let mut painted = ui.paint(&mut cv, force);
        // The frame's hit-test follows the painted title row.
        let geo = ui.title_geometry();
        if self.title_sent.as_ref() != Some(&geo) {
            #[cfg(windows)]
            crate::frame::set_caption(crate::frame::Caption {
                height: geo.height,
                controls: geo.controls.clone(),
                buttons_left: geo.buttons_left,
                max_button: geo.max_button,
            });
            self.title_sent = Some(geo);
        }
        if let Some((area, dy)) = painted.copy
            && !platform::screen_copy(gfx.hwnd, area, dy)
        {
            painted.rects.push(area);
        }
        let rects: Vec<softbuffer::Rect> = painted
            .rects
            .iter()
            .filter_map(|r| {
                Some(softbuffer::Rect {
                    x: r.x.max(0) as u32,
                    y: r.y.max(0) as u32,
                    width: NonZeroU32::new(r.w.max(0) as u32)?,
                    height: NonZeroU32::new(r.h.max(0) as u32)?,
                })
            })
            .collect();
        if rects.is_empty() {
            return;
        }
        if let Err(e) = buf.present_with_damage(&rects) {
            eprintln!("ffwd: present failed: {e}");
        }
        if ui.stats.first_frame_ms.is_none() {
            ui.stats.first_frame_ms = Some(self.t0.elapsed().as_secs_f64() * 1000.0);
            trace(self.t0, "first frame presented");
        }
        trace(
            self.t0,
            &format!(
                "present #{}: {} rect(s), {} px, paint {:.2} ms{}",
                ui.stats.presents,
                rects.len(),
                ui.stats.last_damage_px,
                ui.stats.last_paint_ms,
                if painted.copy.is_some() { ", scroll by copy" } else { "" }
            ),
        );
    }

    fn smoke_check(&mut self, el: &ActiveEventLoop) {
        if !self.smoke || self.smoke_reported {
            return;
        }
        let Some(ui) = &self.ui else { return };
        let diff_ready = ui.r.diff.is_some() || ui.r.details.as_ref().is_some_and(|d| d.files.is_empty());
        if ui.r.log_done && ui.r.details.is_some() && diff_ready && ui.damage.is_empty() {
            self.smoke_reported = true;
            println!(
                "{{\"first_frame_ms\":{:.1},\"commits\":{},\"log_ms\":{:.1},\"first_rows_ms\":{:.1},\"presents\":{},\"remote\":{}}}",
                ui.stats.first_frame_ms.unwrap_or(-1.0),
                ui.r.commits.len(),
                ui.r.log_ms,
                ui.r.first_batch_ms.unwrap_or(-1.0),
                ui.stats.presents,
                ui.remote
            );
            el.exit();
        }
    }

    fn key(&mut self, ev: &winit::event::KeyEvent) {
        if ev.state != ElementState::Pressed {
            return;
        }
        let Some(ui) = &mut self.ui else { return };
        let ctrl = self.mods.control_key() || self.mods.super_key();
        let k = match &ev.logical_key {
            WKey::Named(n) => match n {
                NamedKey::ArrowUp if self.mods.shift_key() => Some(Key::ShiftUp),
                NamedKey::ArrowDown if self.mods.shift_key() => Some(Key::ShiftDown),
                NamedKey::ArrowUp => Some(Key::Up),
                NamedKey::ArrowLeft => Some(Key::Left),
                NamedKey::ArrowRight => Some(Key::Right),
                NamedKey::Delete => Some(Key::Delete),
                NamedKey::Backspace if ctrl => Some(Key::CtrlBackspace),
                NamedKey::ArrowDown => Some(Key::Down),
                NamedKey::PageUp => Some(Key::PageUp),
                NamedKey::PageDown => Some(Key::PageDown),
                NamedKey::Home => Some(Key::Home),
                NamedKey::End => Some(Key::End),
                NamedKey::Tab if ctrl && self.mods.shift_key() => Some(Key::PrevTab),
                NamedKey::Tab if ctrl => Some(Key::NextTab),
                NamedKey::Tab if self.mods.shift_key() => Some(Key::BackTab),
                NamedKey::Tab => Some(Key::Tab),
                NamedKey::Enter if ctrl => Some(Key::CtrlEnter),
                NamedKey::Enter => Some(Key::Enter),
                NamedKey::Escape => Some(Key::Esc),
                NamedKey::Backspace => Some(Key::Backspace),
                NamedKey::Space if !ctrl => Some(Key::Char(' ')),
                _ => None,
            },
            WKey::Character(s) if ctrl && (s.eq_ignore_ascii_case("k") || s.eq_ignore_ascii_case("p")) => {
                Some(Key::Palette)
            }
            WKey::Character(s) if ctrl => {
                // Shift changes the produced character ("T" for t); the key
                // without modifiers says which key it was.
                use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
                let base = ev.key_without_modifiers();
                let c = match &base {
                    WKey::Character(b) => b.chars().next(),
                    _ => s.chars().next(),
                }
                .map(|c| c.to_ascii_lowercase());
                c.map(|c| if self.mods.shift_key() { Key::CtrlShift(c) } else { Key::Ctrl(c) })
            }
            WKey::Character(s) => {
                for c in s.chars().filter(|c| !c.is_control()) {
                    ui.key(Key::Char(c));
                }
                None
            }
            _ => None,
        };
        if let Some(k) = k {
            ui.key(k);
        }
        self.after_input();
    }

    /// Work the UI asked for that needs the window or the event loop.
    fn after_input(&mut self) {
        self.process_update_request();
        if let (Some(ui), Some(g)) = (&mut self.ui, &self.gfx)
            && std::mem::take(&mut ui.theme_changed)
        {
            platform::dark_title_bar(g.hwnd, !crate::theme::is_light());
        }
        if self.ui.as_mut().is_some_and(|ui| ui.take_update_check_requested()) {
            self.spawn_update_check(true);
        }
        if let (Some(ui), Some(g)) = (&mut self.ui, &self.gfx)
            && std::mem::take(&mut ui.title_dirty)
        {
            let t = ui.window_title();
            if t != self.title {
                g.window.set_title(&t);
                self.title = t;
            }
        }
    }

    /// One update check per run, after the first frame; never in agent runs.
    fn start_update_check(&mut self) {
        if self.updates_started || self.smoke {
            return;
        }
        self.updates_started = true;
        self.spawn_update_check(false);
    }

    fn spawn_update_check(&mut self, force: bool) {
        let Some(mut policy) = self.ui.as_ref().map(|ui| ui.update_policy()) else { return };
        policy.force = force;
        self.updates_forced |= force;
        let proxy = Mutex::new(self.proxy.clone());
        crate::update::spawn_check(policy, move |r| {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::UpdateFound(r));
            }
        });
    }

    fn process_update_request(&mut self) {
        if !self.ui.as_mut().is_some_and(|ui| ui.take_update_requested()) || self.update_installing {
            return;
        }
        let Some(c) = self.update_offer.clone() else { return };
        self.update_installing = true;
        if let Some(ui) = &mut self.ui {
            ui.set_update_message(format!("Downloading ffwd {}…", c.version));
        }
        let proxy = Mutex::new(self.proxy.clone());
        crate::update::spawn_install(c, move |r| {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::UpdateFinished(r));
            }
        });
    }

    /// Plain chrome in the theme's colours (top bar, tabs, sidebar, status
    /// bar), presented before the fonts are ready.
    fn present_chrome(&mut self) {
        let Some(g) = &mut self.gfx else { return };
        let (w, h) = self.size;
        if w == 0 || h == 0 {
            return;
        }
        let s = g.window.scale_factor() as f32;
        let px = |v: f32| (v * s).round() as usize;
        let Ok(mut buf) = g.surface.buffer_mut() else { return };
        if buf.len() < w * h {
            return;
        }
        let m = crate::theme::metrics();
        // No tab strip (it shows with a second repository) and no status bar
        // (it is silent until there is news).
        let bar = px(m.top_bar_h).min(h);
        let side = px(236.0).min(w / 4);
        for y in 0..h {
            let row = &mut buf[y * w..(y + 1) * w];
            if y < bar {
                row.fill(crate::theme::BG_BAR());
            } else {
                row[..side].fill(crate::theme::BG_SIDEBAR());
                row[side..].fill(crate::theme::BG());
            }
        }
        if buf.present().is_ok() {
            trace(self.t0, "chrome presented");
        }
    }

    /// Builds the UI once the fonts are parsed and paints it.
    fn finish_start(&mut self, el: &ActiveEventLoop, framed: bool) {
        let Some(Loaded { te, fonts, settings, state }) = self.font_thread.take().and_then(|t| t.join().ok()).flatten()
        else {
            eprintln!("ffwd: no usable UI font found");
            self.exit_code = 1;
            el.exit();
            return;
        };
        trace(self.t0, "fonts ready");
        let Some(window) = self.gfx.as_ref().map(|g| g.window.clone()) else { return };
        let sz = window.inner_size();
        let new = (sz.width as usize, sz.height as usize);
        if new != self.size {
            self.size = new;
            if let (Some(g), Some(w), Some(h)) = (&mut self.gfx, NonZeroU32::new(sz.width), NonZeroU32::new(sz.height))
            {
                let _ = g.surface.resize(w, h);
            }
        }
        let mut ui = Ui::new(
            te,
            fonts,
            settings,
            state,
            self.first.clone().map(|p| (1, p)),
            self.sinks.clone(),
            self.size.0,
            self.size.1,
            window.scale_factor() as f32,
        );
        ui.remote = platform::is_remote_session();
        ui.set_system_light(window.theme() == Some(winit::window::Theme::Light));
        // Fetches the open repository in the background (FF-39).
        ui.start_auto_fetch_clock();
        if ui.chrome == Chrome::Windows11 && !framed {
            // Without the frame hook the system caption stays; no second set of buttons.
            ui.chrome = Chrome::Native;
            ui.resize(self.size.0, self.size.1, window.scale_factor() as f32);
        }
        for (id, m) in self.pending.drain(..) {
            ui.on_tab_msg(id, m);
        }
        self.ui = Some(ui);
        trace(self.t0, "ui built");
        self.after_input();
        self.render();
        self.start_update_check();
        self.smoke_check(el);
    }

    fn record_window_geometry(&mut self) {
        let Some(g) = &self.gfx else { return };
        if g.window.is_minimized().unwrap_or(false) {
            return;
        }
        let max = g.window.is_maximized();
        self.was_maximized = max;
        if !max {
            let sz = g.window.inner_size();
            let s = g.window.scale_factor();
            if sz.width > 0 && sz.height > 0 && s.is_finite() && s > 0.0 {
                let lw = (sz.width as f64 / s).round().clamp(720.0, 7680.0) as u32;
                let lh = (sz.height as f64 / s).round().clamp(420.0, 4320.0) as u32;
                self.normal_size = Some((lw, lh));
            }
        }
    }

    fn persist_window_geometry(&self) {
        let mut entries: Vec<(&str, String)> = Vec::new();
        if let Some((w, h)) = self.normal_size {
            entries.push(("window.width", w.to_string()));
            entries.push(("window.height", h.to_string()));
        }
        entries.push(("window.maximized", if self.was_maximized { "true" } else { "false" }.to_string()));
        let refs: Vec<(&str, &str)> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
        crate::settings::Settings::save_state_batch_sync(&refs);
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let monitor = el.primary_monitor().map(|m| {
            let sz = m.size().to_logical::<f64>(m.scale_factor());
            (sz.width, sz.height)
        });
        let (init_w, init_h) = initial_window_size(self.saved_size, monitor);
        if self.normal_size.is_none() {
            self.normal_size = Some((init_w.round() as u32, init_h.round() as u32));
        }
        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title("ffwd")
            .with_inner_size(LogicalSize::new(init_w, init_h))
            .with_min_inner_size(LogicalSize::new(720.0, 420.0))
            .with_maximized(!self.smoke && self.saved_maximized)
            .with_visible(false);
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_drag_and_drop(false);
            if self.smoke {
                attrs = attrs.with_skip_taskbar(true).with_active(false);
            }
        }
        #[cfg(target_os = "macos")]
        {
            // The top bar runs under the traffic lights (Chrome::MacInset).
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs = attrs.with_titlebar_transparent(true).with_fullsize_content_view(true).with_title_hidden(true);
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("ffwd: cannot create window: {e}");
                self.exit_code = 1;
                el.exit();
                return;
            }
        };
        trace(self.t0, "window created");
        crate::icon::apply(&window, window.scale_factor());
        let surface = Context::new(window.clone()).and_then(|ctx| Surface::new(&ctx, window.clone()));
        let surface = match surface {
            Ok(s) => s,
            Err(e) => {
                eprintln!("ffwd: cannot create a drawing surface: {e}");
                self.exit_code = 1;
                el.exit();
                return;
            }
        };
        let hwnd = match raw_window_handle::HasWindowHandle::window_handle(&*window).map(|h| h.as_raw()) {
            Ok(raw_window_handle::RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        trace(self.t0, "surface created");
        platform::dark_title_bar(hwnd, !crate::theme::is_light());
        // Before reading the size: removing the caption grows the client area.
        #[cfg(windows)]
        let framed = {
            let p = Mutex::new(self.proxy.clone());
            crate::frame::install(hwnd, move || {
                if let Ok(p) = p.lock() {
                    let _ = p.send_event(UserEvent::Frame);
                }
            })
        };
        #[cfg(not(windows))]
        let framed = false;
        trace(self.t0, "title bar themed");
        let sz = window.inner_size();
        self.size = (sz.width as usize, sz.height as usize);
        let mut gfx = Gfx { window, surface, hwnd };
        if let (Some(w), Some(h)) = (NonZeroU32::new(sz.width), NonZeroU32::new(sz.height)) {
            let _ = gfx.surface.resize(w, h);
        }
        if self.smoke {
            if !platform::cloak_and_show(hwnd) {
                eprintln!("ffwd: refusing --smoke without a cloaked window");
                self.exit_code = 1;
                el.exit();
                return;
            }
        } else {
            gfx.window.set_visible(true);
        }
        trace(self.t0, "shown");
        self.gfx = Some(gfx);
        if self.font_thread.as_ref().is_some_and(|t| t.is_finished()) {
            return self.finish_start(el, framed);
        }
        // Fonts are still parsing: the window shows its chrome now (rule 3)
        // and the UI follows on FontsReady.
        self.present_chrome();
        self.waiting_fonts = Some(framed);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Msg(id, m) => match &mut self.ui {
                Some(ui) => {
                    let done_before = ui.r.log_done;
                    ui.on_tab_msg(id, m);
                    if !done_before && ui.r.log_done {
                        trace(self.t0, &format!("history done: {} commits", ui.r.commits.len()));
                    }
                }
                None => self.pending.push((id, m)),
            },
            UserEvent::Frame => {
                self.record_window_geometry();
                if let (Some(ui), Some(g)) = (&mut self.ui, &self.gfx) {
                    #[cfg(windows)]
                    let state = crate::frame::max_button_state();
                    #[cfg(not(windows))]
                    let state = (false, false);
                    ui.set_frame_state(state, g.window.is_maximized());
                }
            }
            UserEvent::UpdateFound(result) => match result {
                Ok(crate::update::Outcome::Found(c)) => {
                    if let Some(ui) = &mut self.ui {
                        ui.offer_update(&c.version);
                    }
                    self.update_offer = Some(c);
                }
                Ok(crate::update::Outcome::Off(why)) => {
                    if let Some(ui) = &mut self.ui {
                        ui.set_update_message(why);
                    }
                }
                Ok(crate::update::Outcome::UpToDate) => {
                    if let Some(ui) = &mut self.ui
                        && self.updates_forced
                    {
                        ui.set_update_message(format!("ffwd {} is the newest version.", env!("CARGO_PKG_VERSION")));
                    }
                }
                Ok(crate::update::Outcome::Skipped) => {}
                // A failed background check is not worth an alarm; it is
                // shown quietly and retried tomorrow.
                Err(e) => {
                    if let Some(ui) = &mut self.ui {
                        ui.set_update_message(format!("Update check failed: {e}"));
                    }
                }
            },
            UserEvent::UpdateFinished(result) => {
                self.update_installing = false;
                match result {
                    // The setup waits for ffwd to close, installs and restarts it.
                    Ok(()) => el.exit(),
                    Err(e) => {
                        if let Some(ui) = &mut self.ui {
                            ui.set_update_message(format!("Update failed: {e}"));
                        }
                    }
                }
            }
            UserEvent::FontsReady => {
                if let Some(framed) = self.waiting_fonts.take() {
                    self.finish_start(el, framed);
                }
            }
            UserEvent::SmokeTimeout => {
                eprintln!("ffwd: smoke timed out after 30 s");
                self.exit_code = 3;
                el.exit();
            }
        }
        self.after_input();
        self.request();
        self.smoke_check(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => {
                self.record_window_geometry();
                el.exit();
            }
            WindowEvent::Resized(sz) => {
                let new = (sz.width as usize, sz.height as usize);
                if new == self.size {
                    return;
                }
                self.size = new;
                if let (Some(g), Some(w), Some(h)) =
                    (&mut self.gfx, NonZeroU32::new(sz.width), NonZeroU32::new(sz.height))
                {
                    let _ = g.surface.resize(w, h);
                }
                self.record_window_geometry();
                if let (Some(ui), Some(g)) = (&mut self.ui, &self.gfx) {
                    ui.resize(new.0, new.1, g.window.scale_factor() as f32);
                    ui.set_remote(platform::is_remote_session());
                    let max_state = ui.max_state;
                    ui.set_frame_state(max_state, g.window.is_maximized());
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(g) = &self.gfx {
                    crate::icon::apply(&g.window, scale_factor);
                }
                if let Some(ui) = &mut self.ui {
                    ui.resize(self.size.0, self.size.1, scale_factor as f32);
                }
            }
            WindowEvent::RedrawRequested => {
                if self.ui.is_none() && self.waiting_fonts.is_some() {
                    // Resized or exposed while the fonts still load.
                    return self.present_chrome();
                }
                self.render();
                self.smoke_check(el);
                return;
            }
            // RDP connects and disconnects resize and refocus the window, so the
            // session type is re-read on those events (no timer, no polling).
            WindowEvent::ThemeChanged(t) => {
                if let Some(ui) = &mut self.ui {
                    ui.set_system_light(t == winit::window::Theme::Light);
                }
                self.after_input();
                self.render();
            }
            WindowEvent::Focused(focused) => {
                if let Some(ui) = &mut self.ui {
                    ui.set_active(focused);
                    if focused {
                        ui.set_remote(platform::is_remote_session());
                        // Files may have changed outside ffwd.
                        ui.on_window_focus();
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } => self.key(&event),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as i32, position.y as i32);
                if let Some(ui) = &mut self.ui {
                    ui.pointer(self.cursor.0, self.cursor.1);
                }
                self.sync_cursor();
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(ui) = &mut self.ui {
                    ui.pointer_left();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                let (x, y) = self.cursor;
                let action = self.ui.as_mut().and_then(|ui| {
                    ui.release(x, y);
                    ui.win_action.take()
                });
                match (action, &self.gfx) {
                    (Some(WinAction::Minimize), Some(g)) => g.window.set_minimized(true),
                    (Some(WinAction::Close), _) => el.exit(),
                    _ => {}
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let (x, y) = self.cursor;
                let ctrl = if cfg!(target_os = "macos") { self.mods.super_key() } else { self.mods.control_key() };
                let shift = self.mods.shift_key();
                if let Some(ui) = &mut self.ui {
                    ui.click_mods = (ctrl, shift);
                    ui.click(x, y);
                }
                self.sync_cursor();
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                let (x, y) = self.cursor;
                if let Some(ui) = &mut self.ui {
                    ui.right_click(x, y);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Middle, .. } => {
                let (x, y) = self.cursor;
                if let Some(ui) = &mut self.ui {
                    ui.middle_click(x, y);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = self.cursor;
                if let Some(ui) = &mut self.ui {
                    // Sideways: a touchpad's horizontal swipe, or Shift with
                    // the wheel (FF-41 horizontal scroll).
                    let shift = self.mods.shift_key();
                    let (dx, dy) = match delta {
                        MouseScrollDelta::LineDelta(dx, dy) => (-dx * 48.0, -dy),
                        MouseScrollDelta::PixelDelta(p) => {
                            (-(p.x as f32), -(p.y as f32) / ui.lay.row_h.max(1) as f32 / 3.0)
                        }
                    };
                    if shift && dx == 0.0 {
                        ui.wheel_h(x, y, dy * 48.0 * 3.0);
                    } else {
                        if dx != 0.0 {
                            ui.wheel_h(x, y, dx);
                        }
                        if dy != 0.0 {
                            ui.wheel(x, y, dy * 3.0);
                        }
                    }
                }
            }
            _ => return,
        }
        self.after_input();
        self.request();
    }
}

fn saved_window_geometry(state: &crate::settings::Settings) -> (Option<(f64, f64)>, bool) {
    let w = state.get("window.width").and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 720.0);
    let h = state.get("window.height").and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 420.0);
    let max = state.get("window.maximized") == Some("true");
    (w.zip(h), max)
}

fn initial_window_size(saved: Option<(f64, f64)>, monitor: Option<(f64, f64)>) -> (f64, f64) {
    if let Some((w, h)) = saved {
        let (max_w, max_h) = monitor.map_or((3840.0, 2160.0), |(mw, mh)| (mw.max(720.0), mh.max(420.0)));
        return (w.clamp(720.0, max_w), h.clamp(420.0, max_h));
    }
    if let Some((mw, mh)) = monitor
        && mw.is_finite()
        && mh.is_finite()
        && mw > 0.0
        && mh > 0.0
    {
        let w = (mw * 0.78).clamp(960.0, 1920.0).min((mw - 40.0).max(720.0));
        let h = (mh * 0.80).clamp(640.0, 1200.0).min((mh - 80.0).max(420.0));
        return (w.round(), h.round());
    }
    (1600.0, 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_size_scales_to_monitor_and_clamps_saved() {
        // 4K at 150% DPI -> 2560x1440 logical: comfortable ~75-80% window.
        assert_eq!(initial_window_size(None, Some((2560.0, 1440.0))), (1920.0, 1152.0));
        // 1080p at 100% DPI -> 1920x1080 logical.
        assert_eq!(initial_window_size(None, Some((1920.0, 1080.0))), (1498.0, 864.0));
        // Saved size is kept and clamped to the monitor bounds.
        assert_eq!(initial_window_size(Some((1800.0, 1100.0)), Some((2560.0, 1440.0))), (1800.0, 1100.0));
        assert_eq!(initial_window_size(Some((2400.0, 1300.0)), Some((1920.0, 1080.0))), (1920.0, 1080.0));
        // Fallback when monitor size is unavailable.
        assert_eq!(initial_window_size(None, None), (1600.0, 1000.0));
    }

    #[test]
    fn saved_geometry_parses_state_values() {
        let s = crate::settings::Settings::parse("[window]\nwidth = 1820\nheight = 1080\nmaximized = true\n");
        assert_eq!(saved_window_geometry(&s), (Some((1820.0, 1080.0)), true));
        let tiny = crate::settings::Settings::parse("[window]\nwidth = 100\nheight = 100\n");
        assert_eq!(saved_window_geometry(&tiny), (None, false));
    }
}
