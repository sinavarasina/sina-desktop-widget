//! Shared headless runtime helpers and synthetic fixtures for integration tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use sina_shell::app::set_config_path_override;
use sina_shell::ipc::parse_ipc_command;
use sina_shell::{ShellMsg, SinaDesktopWidget};
use waywi::prelude::*;
use waywi::system::{
    ByteSize, CpuSnapshot, LoadAverage, MemorySnapshot, NetInterfaceKind, NetInterfaceSnapshot,
    NetLinkState, NetworkSnapshot,
};

pub(crate) fn synthetic_rt() -> HeadlessRuntime<SinaDesktopWidget> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_cfg = std::env::temp_dir().join(format!(
        "sina-desktop-widget-int-test-{}-{seq}.toml",
        std::process::id()
    ));
    // Best-effort cleanup so each test boots from clean default config.
    let _ = std::fs::remove_file(&tmp_cfg);
    set_config_path_override(Some(tmp_cfg));

    let rt = HeadlessRuntime::<SinaDesktopWidget>::new_with_renderer(
        Capabilities::new(),
        vec![OutputInfo {
            id: OutputId(1),
            name: Some(String::from("eDP-1")),
            logical_size: LogicalSize::new(px(1920.0), px(1080.0)),
            ..OutputInfo::default()
        }],
        RendererPreference::Software,
    )
    .expect("headless sina-desktop-widget runtime boots");
    set_config_path_override(None);
    rt
}

/// Processes queued messages and deterministically settles all active VSync animations.
pub(crate) fn settle_ui_anims(rt: &mut HeadlessRuntime<SinaDesktopWidget>) {
    rt.step().expect("step succeeds");
    let mut t = Instant::now();
    for _ in 0..4 {
        if !rt.state().is_animating_ui() {
            break;
        }
        t += Duration::from_secs(2);
        rt.enqueue(ShellMsg::AnimationFrame(t));
        rt.step().expect("animation step succeeds");
    }
}

pub(crate) fn send_ipc(rt: &mut HeadlessRuntime<SinaDesktopWidget>, raw: &str) {
    let msg = parse_ipc_command(raw).unwrap_or_else(|| panic!("IPC command parsed: {raw}"));
    rt.enqueue(msg);
    settle_ui_anims(rt);
}

pub(crate) fn populate_sample_metrics(rt: &mut HeadlessRuntime<SinaDesktopWidget>) {
    rt.enqueue(ShellMsg::HyprEvent(Box::new(HyprlandEvent::ActiveWindow {
        class: String::from("foot"),
        title: String::from("foot"),
    })));
    rt.enqueue(ShellMsg::AudioUpdated(Arc::new(AudioSnapshot {
        default_sink_id: Some(1),
        sinks: vec![AudioDevice {
            id: 1,
            name: String::from("alsa_output.pci-0000_0c_00.6.analog-stereo"),
            description: String::from("Ryzen HD Audio Controller Line Out"),
            is_default: true,
            volume: AudioVolume {
                linear: 0.24,
                ..AudioVolume::default()
            },
            ..AudioDevice::default()
        }],
        ..AudioSnapshot::default()
    })));
    rt.enqueue(ShellMsg::CpuSampled(CpuSnapshot {
        total_percent: 3.0,
        per_core_percent: vec![3.0],
        per_core_freq_khz: vec![2_500_000],
        load_avg: LoadAverage {
            one: 0.42,
            ..LoadAverage::default()
        },
        logical_cores: 8,
        timestamp: Instant::now(),
    }));
    rt.enqueue(ShellMsg::MemorySampled(MemorySnapshot {
        total: ByteSize::from_kib(16 * 1024 * 1024),
        available: ByteSize::from_kib(10 * 1024 * 1024),
        used: ByteSize::from_kib(4 * 1024 * 1024),
        swap_total: ByteSize::from_kib(4 * 1024 * 1024),
        swap_used: ByteSize::ZERO,
        swap_available: ByteSize::from_kib(4 * 1024 * 1024),
        psi: None,
    }));
    rt.enqueue(ShellMsg::NetworkSampled(NetworkSnapshot {
        interfaces: vec![NetInterfaceSnapshot {
            name: String::from("wlan0"),
            kind: NetInterfaceKind::Wifi,
            link_state: NetLinkState::Up,
            carrier: Some(true),
            link_speed_mbps: Some(866),
            ipv4: Some(String::from("192.168.1.42")),
            ipv6: None,
            gateway: Some(String::from("192.168.1.1")),
            wireless_signal_dbm: Some(-55),
            wireless_freq_mhz: Some(5180),
            rx_total: ByteSize::from_bytes(1024 * 1024),
            tx_total: ByteSize::from_bytes(512 * 1024),
            rx_bytes_per_sec: 196.0,
            tx_bytes_per_sec: 114.0,
            rx_packets_per_sec: 2.0,
            tx_packets_per_sec: 1.0,
        }],
        total_rx_bytes_per_sec: 196.0,
        total_tx_bytes_per_sec: 114.0,
        timestamp: Instant::now(),
    }));
}
