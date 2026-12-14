//! Hyprland ScreenCast / Share Picker (`--share-picker`) compatible with
//! `xdg-desktop-portal-hyprland` (`screencopy:custom_picker_binary`).
//!
//! Delegates transparently to the running `sina-desktop-widget` daemon so the picker opens as a
//! non-intrusive popup anchored under the bar's Privacy pill, falling back cleanly to a standalone
//! window when the daemon is not running.

pub mod bridge;
pub mod host;
pub mod preview;
pub mod protocol;
pub mod state;
pub mod view;

use std::io::Write;
use std::sync::{Arc, Mutex};

use waywi::prelude::*;

use self::state::{PickerMsg, SharePickerState};

/// Runs the Hyprland share picker and writes `[SELECTION]...` to stdout (with NO trailing `\n`,
/// matching `hyprland-share-picker` byte-for-byte).
pub fn run_share_picker(args: &[String]) {
    let allow_token = args.iter().any(|a| a == "--allow-token" || a == "-r");

    // 1. Prefer delegating to the running bar daemon (non-intrusive Privacy-pill popup).
    if let Some(daemon_outcome) = bridge::try_delegate_to_daemon(allow_token) {
        if let Some(selection) = daemon_outcome {
            print!("{selection}");
            let _ = std::io::stdout().flush();
        }
        return;
    }

    // 2. Fallback: standalone WayWi overlay when the bar daemon is not running.
    let shared_result: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let capture_slot = Arc::clone(&shared_result);

    INIT_OPTIONS.with(|cell| {
        *cell.borrow_mut() = Some((allow_token, capture_slot));
    });

    let startup_cfg = crate::app::config::WidgetConfig::load_from_path(
        &crate::app::config::WidgetConfig::default_path(),
    );
    let renderer_pref = std::env::var("SINA_RENDERER")
        .ok()
        .and_then(|v| crate::app::config::RendererMode::parse(&v))
        .unwrap_or(startup_cfg.general.renderer)
        .to_preference();

    if let Err(err) = App::new()
        .name("sina-share-picker")
        .renderer(renderer_pref)
        .memory(MemoryConfig::low_memory())
        .run::<SharePickerApp>()
    {
        eprintln!("[XDPH_PICKER_ERROR] {err}");
        std::process::exit(1);
    }

    if let Some(selection) = shared_result
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
    {
        print!("{selection}");
        let _ = std::io::stdout().flush();
    }
}

type PickerOutSlot = Arc<Mutex<Option<String>>>;

std::thread_local! {
    static INIT_OPTIONS: std::cell::RefCell<Option<(bool, PickerOutSlot)>> =
        const { std::cell::RefCell::new(None) };
}

pub struct SharePickerApp;

impl Application for SharePickerApp {
    type State = SharePickerState;
    type Message = PickerMsg;

    fn init(ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
        let (allow_token, out_slot) = INIT_OPTIONS
            .with(|cell| cell.borrow_mut().take())
            .unwrap_or_else(|| (false, Arc::new(Mutex::new(None))));
        Ok(SharePickerState::init_from_env(allow_token, out_slot, ctx))
    }

    fn update(
        state: &mut Self::State,
        msg: Self::Message,
        ctx: &mut EffectCtx<'_, Self::Message>,
    ) -> Result<()> {
        state.update(msg, ctx);
        Ok(())
    }

    fn view(state: &Self::State) -> Surfaces<Self::Message> {
        view::build_standalone_picker_surfaces(state)
    }

    fn subscriptions(state: &Self::State) -> Subscriptions<Self::Message> {
        let mut subs = Subscriptions::new();
        if !state.selecting_region {
            subs.push(ForeignToplevel::subscribe(PickerMsg::ToplevelsUpdated));
        }
        subs
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use waywi::app::HeadlessRuntime;
    use waywi::capabilities::{Capabilities, Capability};
    use waywi::geometry::{LogicalPx, LogicalSize, Point, ScaleFactor};
    use waywi::prelude::*;

    use super::state::{PickerMsg, PickerTab, SharePickerState};
    use super::view;

    struct TestPickerApp;

    impl Application for TestPickerApp {
        type State = SharePickerState;
        type Message = PickerMsg;

        fn init(ctx: &mut EffectCtx<'_, Self::Message>) -> Result<Self::State> {
            let out = TEST_OUT.with(|c| c.borrow().clone());
            Ok(SharePickerState::init_with_raw_lists(
                true,
                "4:DP-1:0:0:1920:1080;",
                "42[HC>]firefox[HT>]Docs — Firefox[HE>]18000006[HA>]",
                "101[HN>]1:1[HM>]4:DP-1[HE>]102[HN>]4:code[HM>]4:DP-1[HE>]",
                out,
                ctx,
            ))
        }

        fn update(
            state: &mut Self::State,
            msg: Self::Message,
            ctx: &mut EffectCtx<'_, Self::Message>,
        ) -> Result<()> {
            state.update(msg, ctx);
            Ok(())
        }

        fn view(state: &Self::State) -> Surfaces<Self::Message> {
            view::build_standalone_picker_surfaces(state)
        }
    }

    std::thread_local! {
        static TEST_OUT: std::cell::RefCell<Arc<Mutex<Option<String>>>> =
            std::cell::RefCell::new(Arc::new(Mutex::new(None)));
    }

    #[test]
    fn share_picker_renders_all_four_tabs_and_emits_xdph_selection() {
        let out = Arc::new(Mutex::new(None));
        TEST_OUT.with(|c| *c.borrow_mut() = Arc::clone(&out));

        let mut caps = Capabilities::new();
        caps.set(Capability::LayerShell, true);
        caps.set(Capability::Screencopy, true);
        caps.set(Capability::ToplevelScreencopy, true);
        let outputs = vec![OutputInfo {
            id: OutputId(1),
            name: Some(String::from("DP-1")),
            description: Some(String::from("Xiaomi Monitor (DP-1)")),
            make: String::new(),
            model: String::new(),
            logical_position: Point::ZERO,
            logical_size: LogicalSize::new(LogicalPx(1920.0), LogicalPx(1080.0)),
            physical_size_mm: (600, 340),
            scale_factor: ScaleFactor::ONE,
            refresh_mhz: 144_000,
            transform: waywi::display::OutputTransform::Normal,
        }];

        let mut rt = HeadlessRuntime::<TestPickerApp>::new(caps, outputs).unwrap();
        rt.step().unwrap();

        assert_eq!(rt.state().monitors[0].name, "DP-1");
        assert_eq!(rt.state().workspaces[0].name, "1");
        assert_eq!(rt.state().workspaces[1].name, "code");

        for tab in PickerTab::ALL {
            rt.enqueue(PickerMsg::SelectTab(tab));
            rt.step().unwrap();
            let buf = rt
                .rendered_buffer("sina-share-picker")
                .expect("share picker surface renders");
            assert!(buf.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        }

        // Switch to Workspaces, select workspace `code` (XDPH id=102), check Remember, and confirm.
        rt.enqueue(PickerMsg::SelectTab(PickerTab::Workspaces));
        rt.enqueue(PickerMsg::SelectIndex(1));
        rt.enqueue(PickerMsg::ToggleRemember);
        rt.enqueue(PickerMsg::Confirm);
        rt.step().unwrap();

        let emitted = out.lock().unwrap().clone();
        assert_eq!(emitted.as_deref(), Some("[SELECTION]r/workspace-id:102"));
    }
}
