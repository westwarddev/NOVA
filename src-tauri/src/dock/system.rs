//! The dock's own corner for what the taskbar showed at the bottom right: the network, the
//! volume and the battery. Read every two seconds while the dock is there; the page sets the
//! volume itself (`media_volume_set`) and opens Windows' own pages for the rest.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NetworkKind {
    Wifi,
    Wired,
    #[default]
    None,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub kind: NetworkKind,
    /// The Wi-Fi's name, or the wired network's.
    pub name: Option<String>,
    /// Wi-Fi signal, 0–5 bars as Windows counts them.
    pub bars: Option<u8>,
    /// Reaches the internet (not only the local network).
    pub internet: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    /// 0.0–1.0.
    pub level: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub percent: u8,
    /// On the charger.
    pub charging: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockSystem {
    pub network: Network,
    /// None without an output device.
    pub volume: Option<Volume>,
    /// None on a PC without a battery.
    pub battery: Option<Battery>,
}

/// Everything at once (blocking: a few system calls).
pub fn read() -> DockSystem {
    DockSystem {
        network: network(),
        volume: crate::media::platform::volume().ok().map(|v| Volume { level: v.level, muted: v.muted }),
        battery: battery(),
    }
}

#[cfg(windows)]
fn network() -> Network {
    use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
    let read = || -> windows::core::Result<Network> {
        let profile = NetworkInformation::GetInternetConnectionProfile()?;
        let level = profile.GetNetworkConnectivityLevel().unwrap_or(NetworkConnectivityLevel::None);
        let internet = level == NetworkConnectivityLevel::InternetAccess;
        if profile.IsWlanConnectionProfile().unwrap_or(false) {
            let name = profile.WlanConnectionProfileDetails().and_then(|details| details.GetConnectedSsid()).ok().map(|ssid| ssid.to_string()).filter(|ssid| !ssid.is_empty());
            let bars = profile.GetSignalBars().and_then(|bars| bars.Value()).ok().map(|bars| bars.min(5));
            Ok(Network { kind: NetworkKind::Wifi, name, bars, internet })
        } else {
            let name = profile.ProfileName().ok().map(|name| name.to_string()).filter(|name| !name.is_empty());
            Ok(Network { kind: NetworkKind::Wired, name, bars: None, internet })
        }
    };
    // No profile at all is how Windows says "not connected".
    crate::shell::with_com(false, || Ok(read().unwrap_or_default())).unwrap_or_default()
}

#[cfg(not(windows))]
fn network() -> Network {
    Network::default()
}

#[cfg(windows)]
fn battery() -> Option<Battery> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: fills the struct passed.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    battery_of(status.ACLineStatus, status.BatteryFlag, status.BatteryLifePercent)
}

#[cfg(not(windows))]
fn battery() -> Option<Battery> {
    None
}

/// Windows' power status as the dock shows it: nothing without a battery (flag 128) or
/// when Windows doesn't know (255).
fn battery_of(ac_line: u8, flag: u8, percent: u8) -> Option<Battery> {
    if flag == 255 || flag & 128 != 0 || percent > 100 {
        return None;
    }
    Some(Battery { percent, charging: ac_line == 1 })
}

/// Windows' own page for a part of the corner, by a fixed link.
pub fn open(part: &str) -> Result<(), String> {
    let link = match part {
        "network" => "ms-availablenetworks:",
        "sound" => "ms-settings:sound",
        "battery" => "ms-settings:batterysaver",
        _ => return Err("Unbekannter Teil".into()),
    };
    crate::shell::open_system_link(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_a_battery_only_where_there_is_one() {
        assert_eq!(battery_of(1, 8, 64), Some(Battery { percent: 64, charging: true }));
        assert_eq!(battery_of(0, 1, 90), Some(Battery { percent: 90, charging: false }));
        assert_eq!(battery_of(1, 128, 255), None, "a desktop PC");
        assert_eq!(battery_of(255, 255, 255), None, "unknown");
    }

    #[test]
    fn opens_only_windows_own_pages() {
        assert!(open("https://example.com").is_err());
    }
}
