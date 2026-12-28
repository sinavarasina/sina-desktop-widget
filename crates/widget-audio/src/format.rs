//! PipeWire audio sink/source bar metric and tooltip formatting.

use sina_core::types::{MetricLine, ModuleMetric};
use waywi::prelude::*;

use crate::state::{AudioControlTarget, AudioSnapshotExt, active_port_of};

/// Formats the compact 2-line bar/drawer audio metric and hover tooltip.
#[must_use]
pub fn format_audio_metric(
    audio: Option<&AudioSnapshot>,
    target: AudioControlTarget,
) -> ModuleMetric {
    let is_source = target == AudioControlTarget::Source;
    let Some(audio) = audio else {
        return ModuleMetric {
            lines: vec![
                MetricLine::new("\u{f028}", "0%"),
                MetricLine::new("\u{f036c}", "0%"),
            ],
            tooltip: String::from("Device: PipeWire"),
            inactive: false,
        };
    };

    let sink_vol = audio.target_volume(false);
    let src_vol = audio.target_volume(true);
    let sink_pct = sink_vol.map_or(0.0, AudioVolume::percent).round() as u16;
    let src_pct = src_vol.map_or(0.0, AudioVolume::percent).round() as u16;
    let sink_icon = if sink_pct <= 33 {
        "\u{f026}"
    } else if sink_pct <= 66 {
        "\u{f027}"
    } else {
        "\u{f028}"
    };

    let dev = audio
        .default_sink()
        .map(|d| {
            if d.description.is_empty() {
                d.name.as_str()
            } else {
                d.description.as_str()
            }
        })
        .unwrap_or("Default Sink");

    let dev_line = match audio.default_sink().and_then(active_port_of) {
        Some(port) => {
            let port_label = if port.description.is_empty() {
                port.name.as_str()
            } else {
                port.description.as_str()
            };
            format!("Device: {dev} ({port_label})")
        }
        None => format!("Device: {dev}"),
    };

    let src_dev = audio
        .default_source()
        .map(|d| {
            if d.description.is_empty() {
                d.name.as_str()
            } else {
                d.description.as_str()
            }
        })
        .unwrap_or("Default Source");

    let src_line_tip = match audio.default_source().and_then(active_port_of) {
        Some(port) => {
            let port_label = if port.description.is_empty() {
                port.name.as_str()
            } else {
                port.description.as_str()
            };
            format!("Mic: {src_dev} ({port_label})")
        }
        None => format!("Mic: {src_dev}"),
    };

    let sink_active = !is_source;
    let sink_muted = sink_vol.is_some_and(|v| v.muted);
    let src_muted = src_vol.is_some_and(|v| v.muted);
    let sink_line = if sink_muted {
        MetricLine::new("\u{f075f}", "0%").strikethrough().dimmed()
    } else {
        MetricLine::new(sink_icon, format!("{sink_pct}%"))
    };
    let src_line = if src_muted {
        MetricLine::new("\u{f036d}", if sink_active { "0%" } else { "0%*" })
            .strikethrough()
            .dimmed()
    } else {
        MetricLine::new(
            "\u{f036c}",
            if sink_active {
                format!("{src_pct}%")
            } else {
                format!("{src_pct}%*")
            },
        )
    };
    let control_hint = if sink_active {
        "Control: Speaker (Middle-click: Mic)"
    } else {
        "Control: Mic (Middle-click: Speaker)"
    };

    let bal = audio.target_balance(is_source);
    let tooltip = if bal.abs() >= 0.01 {
        let bal_pct = (bal.abs() * 100.0).round() as u8;
        let side = if bal < 0.0 { "L" } else { "R" };
        format!("{dev_line}\n{src_line_tip}\nBalance: {side} {bal_pct}%\n{control_hint}")
    } else {
        format!("{dev_line}\n{src_line_tip}\n{control_hint}")
    };

    ModuleMetric {
        lines: vec![sink_line, src_line],
        tooltip,
        inactive: sink_muted && src_muted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot_with_mute(sink_muted: bool, src_muted: bool) -> AudioSnapshot {
        let mut snap = AudioSnapshot::default();
        snap.sinks.push(AudioDevice {
            id: 1,
            name: String::from("sink0"),
            description: String::from("Speaker"),
            volume: AudioVolume {
                linear: 0.45,
                muted: sink_muted,
                channels: vec![0.45, 0.45],
                ..AudioVolume::default()
            },
            is_default: true,
            ..AudioDevice::default()
        });
        snap.sources.push(AudioDevice {
            id: 2,
            name: String::from("source0"),
            description: String::from("Mic"),
            volume: AudioVolume {
                linear: 1.0,
                muted: src_muted,
                channels: vec![1.0],
                ..AudioVolume::default()
            },
            is_default: true,
            ..AudioDevice::default()
        });
        snap.default_sink_id = Some(1);
        snap.default_source_id = Some(2);
        snap
    }

    #[test]
    fn formats_fallback_when_pipewire_snapshot_missing() {
        let metric = format_audio_metric(None, AudioControlTarget::Sink);
        assert_eq!(metric.lines.len(), 2);
        assert_eq!(metric.lines[0].text, "0%");
        assert_eq!(metric.lines[1].text, "0%");
        assert_eq!(metric.tooltip, "Device: PipeWire");
        assert!(!metric.inactive);
    }

    #[test]
    fn dims_only_muted_line_unless_both_sink_and_source_are_muted() {
        // Only mic muted (even while mic is active target): speaker stays bright, only mic dims.
        let mic_only = snapshot_with_mute(false, true);
        let metric = format_audio_metric(Some(&mic_only), AudioControlTarget::Source);
        assert!(!metric.inactive);
        assert!(!metric.lines[0].dimmed);
        assert!(!metric.lines[0].strikethrough);
        assert!(metric.lines[1].dimmed);
        assert!(metric.lines[1].strikethrough);

        // Only speaker muted: only speaker dims, mic stays bright.
        let sink_only = snapshot_with_mute(true, false);
        let metric = format_audio_metric(Some(&sink_only), AudioControlTarget::Sink);
        assert!(!metric.inactive);
        assert!(metric.lines[0].dimmed);
        assert!(metric.lines[0].strikethrough);
        assert!(!metric.lines[1].dimmed);
        assert!(!metric.lines[1].strikethrough);

        // Both muted: both lines dim and cell becomes inactive.
        let both = snapshot_with_mute(true, true);
        let metric = format_audio_metric(Some(&both), AudioControlTarget::Sink);
        assert!(metric.inactive);
        assert!(metric.lines[0].dimmed);
        assert!(metric.lines[1].dimmed);
    }
}
