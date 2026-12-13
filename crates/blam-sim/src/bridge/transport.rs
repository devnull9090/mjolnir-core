//! Clean-room model of `Host[41]` (`launcher + 0x180`, 15-slot PlayFab /
//! online session transport `exe+0xc11b4b0`) and `Host[42]` (`launcher + 0x190`,
//! network peer/channel resolver `exe+0xc14fbf8`).

/// Number of virtual slots in `IBlamOnlineSessionTransport` (`exe+0xc11b4b0`).
pub const TRANSPORT_SLOT_COUNT: usize = 15;

/// Descriptor for one virtual slot in `IBlamOnlineSessionTransport` (`Host[41]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransportSlotSpec {
    pub slot: usize,
    pub vtable_offset: usize,
    pub exe_rva: u32,
    pub name: &'static str,
    pub summary: &'static str,
}

/// Complete 15-slot catalog of `Host[41]` (`exe+0xc11b4b0`, ctor `exe+0x7b32060`).
pub const TRANSPORT_SLOTS: [TransportSlotSpec; TRANSPORT_SLOT_COUNT] = [
    TransportSlotSpec { slot: 0, vtable_offset: 0x00, exe_rva: 0x7adbac0, name: "StartOrConnectSession", summary: "Binds session listener / creates async transport task (called by dll+0x4baf10)" },
    TransportSlotSpec { slot: 1, vtable_offset: 0x08, exe_rva: 0x7adbcb0, name: "ShutdownSession", summary: "Tears down active PlayFab/online transport session" },
    TransportSlotSpec { slot: 2, vtable_offset: 0x10, exe_rva: 0x7adbce0, name: "GetHostAddress", summary: "Reads 8-byte session host endpoint ID (called by dll+0x00f4b0)" },
    TransportSlotSpec { slot: 3, vtable_offset: 0x18, exe_rva: 0x7adbeb0, name: "GetLocalPeerAddress", summary: "Reads 8-byte local peer address with high-2-byte endian flip (dll+0x4d1230)" },
    TransportSlotSpec { slot: 4, vtable_offset: 0x20, exe_rva: 0x7adc0c0, name: "GetLocalPeerId", summary: "Reads 8-byte local peer XUID/entity ID (dll+0x4d10c0)" },
    TransportSlotSpec { slot: 5, vtable_offset: 0x28, exe_rva: 0x7adc140, name: "FormatAddress", summary: "Formats 8-byte ID as \"FHaloId(%016llX)\" (dll+0x4d17d0)" },
    TransportSlotSpec { slot: 6, vtable_offset: 0x30, exe_rva: 0x7adbdd0, name: "GetSessionHostId", summary: "Reads 8-byte host ID for lobby/peer matching (dll+0x00f4b0, 0x529520)" },
    TransportSlotSpec { slot: 7, vtable_offset: 0x38, exe_rva: 0x7adc2f0, name: "GetSessionPlayerCount", summary: "Queries UBlamOnlineSessionSubsystem::GetPlayerCount" },
    TransportSlotSpec { slot: 8, vtable_offset: 0x40, exe_rva: 0x7adc420, name: "GetSessionState", summary: "Returns online session state (>1 active; dll+0x00f4b0, 0x205cc0)" },
    TransportSlotSpec { slot: 9, vtable_offset: 0x48, exe_rva: 0x7adc450, name: "CheckSessionValid", summary: "Probes underlying PlayFab session validity" },
    TransportSlotSpec { slot: 10, vtable_offset: 0x50, exe_rva: 0x7adc480, name: "IsSessionReadyForBlam", summary: "Queries UBlamOnlineSessionSubsystem::IsSessionReadyForBlam (dll+0x4d1230, 0x205cc0)" },
    TransportSlotSpec { slot: 11, vtable_offset: 0x58, exe_rva: 0x7adc670, name: "IsLocalHost", summary: "Compares local peer ID against session host ID (dll+0x00f4b0)" },
    TransportSlotSpec { slot: 12, vtable_offset: 0x60, exe_rva: 0x7adc6a0, name: "IsPlayFabTransportActive", summary: "Tests session+0x118 bit 1; selects 8-byte opaque ID vs IPv4 byte-swap (dll+0x1c230, 0x4d10c0..0x529520)" },
    TransportSlotSpec { slot: 13, vtable_offset: 0x68, exe_rva: 0x7adc6d0, name: "IsPeerEndpointOpen", summary: "Looks up byte-swapped 8-byte peer ID in session peer hash table" },
    TransportSlotSpec { slot: 14, vtable_offset: 0x70, exe_rva: 0x7adc7a0, name: "CanSendToPeer", summary: "Validates peer routing when session+0x118 bit 0 is set (dll+0x1c230)" },
];

/// Formats an 8-byte address identically to `Host[41]->slot_5` (`exe+0x7adc140`,
/// `"FHaloId(%016llX)"`) or raw Win32 fallback (`"%02X%02X:..."`).
pub fn format_halo_id(addr: [u8; 8], playfab_active: bool) -> String {
    if playfab_active {
        let val = u64::from_le_bytes(addr);
        format!("FHaloId({val:016X})")
    } else {
        format!(
            "{:02X}{:02X}:{:02X}{:02X}:{:02X}{:02X}:{:02X}{:02X}",
            addr[0], addr[1], addr[2], addr[3], addr[4], addr[5], addr[6], addr[7]
        )
    }
}

/// Byte-swaps the 32-bit IPv4 / 64-bit address prefix exactly as `dll+0x01c230`
/// and `dll+0x529520` do when `Host[41]->slot_12` (`IsPlayFabTransportActive`)
/// returns `false`.
pub const fn swap_ipv4_u32(raw_le: u32) -> u32 {
    raw_le.swap_bytes()
}

/// Clean-room trait representing `Host[41]` (`IBlamOnlineSessionTransport`) so
/// MJOLNIR mods or headless dedicated servers can replace PlayFab Party with
/// LAN, direct UDP, or deterministic in-memory routing.
pub trait OnlineTransportShim {
    fn start_or_connect(&mut self) -> bool;
    fn shutdown(&mut self);
    fn host_address(&self) -> Option<[u8; 8]>;
    fn local_peer_address(&self) -> Option<[u8; 8]>;
    fn local_peer_id(&self) -> Option<[u8; 8]>;
    fn session_player_count(&self) -> u32;
    fn session_state(&self) -> i32;
    fn is_session_ready_for_blam(&self) -> bool;
    fn is_local_host(&self) -> bool;
    fn is_playfab_active(&self) -> bool;
    fn can_send_to_peer(&self, peer_addr: [u8; 8]) -> bool;
}

/// Deterministic LAN / dedicated-server transport shim implementing
/// [`OnlineTransportShim`] without PlayFab Party dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanTransportShim {
    pub active: bool,
    pub host_id: [u8; 8],
    pub local_id: [u8; 8],
    pub peers: Vec<[u8; 8]>,
    pub player_count: u32,
}

impl LanTransportShim {
    pub fn new_host(host_id: [u8; 8], player_count: u32) -> Self {
        Self {
            active: false,
            host_id,
            local_id: host_id,
            peers: Vec::new(),
            player_count,
        }
    }

    pub fn new_client(host_id: [u8; 8], local_id: [u8; 8], player_count: u32) -> Self {
        Self {
            active: false,
            host_id,
            local_id,
            peers: vec![host_id],
            player_count,
        }
    }
}

impl OnlineTransportShim for LanTransportShim {
    fn start_or_connect(&mut self) -> bool {
        self.active = true;
        true
    }

    fn shutdown(&mut self) {
        self.active = false;
    }

    fn host_address(&self) -> Option<[u8; 8]> {
        self.active.then_some(self.host_id)
    }

    fn local_peer_address(&self) -> Option<[u8; 8]> {
        self.active.then_some(self.local_id)
    }

    fn local_peer_id(&self) -> Option<[u8; 8]> {
        self.active.then_some(self.local_id)
    }

    fn session_player_count(&self) -> u32 {
        if self.active {
            self.player_count
        } else {
            0
        }
    }

    fn session_state(&self) -> i32 {
        if self.active {
            2 // > 1 = active session in dll+0x205cc0
        } else {
            0
        }
    }

    fn is_session_ready_for_blam(&self) -> bool {
        self.active
    }

    fn is_local_host(&self) -> bool {
        self.active && self.host_id == self.local_id
    }

    fn is_playfab_active(&self) -> bool {
        // LAN/direct shim uses opaque 8-byte IDs or raw IPv4 consistently without PlayFab Party.
        false
    }

    fn can_send_to_peer(&self, peer_addr: [u8; 8]) -> bool {
        self.active && (peer_addr == self.host_id || self.peers.contains(&peer_addr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_slots_match_cu4_alignment() {
        assert_eq!(TRANSPORT_SLOTS.len(), TRANSPORT_SLOT_COUNT);
        for (i, s) in TRANSPORT_SLOTS.iter().enumerate() {
            assert_eq!(s.slot, i);
            assert_eq!(s.vtable_offset, i * 8);
            assert_ne!(s.exe_rva, 0);
        }
        assert_eq!(TRANSPORT_SLOTS[0].name, "StartOrConnectSession");
        assert_eq!(TRANSPORT_SLOTS[5].name, "FormatAddress");
        assert_eq!(TRANSPORT_SLOTS[12].name, "IsPlayFabTransportActive");
        assert_eq!(TRANSPORT_SLOTS[14].name, "CanSendToPeer");
    }

    #[test]
    fn format_halo_id_matches_playfab_and_raw_modes() {
        let addr = 0x0102_0304_0506_0708u64.to_le_bytes();
        assert_eq!(format_halo_id(addr, true), "FHaloId(0102030405060708)");
        assert_eq!(format_halo_id(addr, false), "0807:0605:0403:0201");
    }

    #[test]
    fn lan_transport_shim_lifecycle() {
        let host = [127, 0, 0, 1, 0, 0, 0, 1];
        let client = [127, 0, 0, 2, 0, 0, 0, 2];
        let mut shim = LanTransportShim::new_client(host, client, 2);
        assert!(!shim.is_session_ready_for_blam());
        assert!(shim.start_or_connect());
        assert!(shim.is_session_ready_for_blam());
        assert!(!shim.is_local_host());
        assert!(shim.session_state() > 1);
        assert!(shim.can_send_to_peer(host));
        assert!(!shim.can_send_to_peer([0; 8]));
        shim.shutdown();
        assert!(!shim.is_session_ready_for_blam());
    }
}
