//! Complete CU4 48-message network protocol catalog (`0..=47`, registered at
//! `0x4c3423..0x4c457b`) and wire codecs.

use crate::bitstream::{BitReader, BitWriter};
use crate::Result;

/// Delivery path accepted by CU4's gateway (`0x52fa90`) and channel dispatcher
/// (`0x4c7d00`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageDeliveryPath {
    OutOfBandOnly,
    InChannelOnly,
    Both,
    UnusedInRelease,
}

/// All 48 CU4 network message IDs (`0..=47`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum NetworkMessageType {
    ConnectRequest = 0,
    ConnectRefuse = 1,
    ConnectEstablish = 2,
    ConnectClosed = 3,
    JoinRequest = 4,
    PeerConnect = 5,
    JoinAbort = 6,
    JoinRefuse = 7,
    LeaveSession = 8,
    LeaveAcknowledge = 9,
    SessionDisband = 10,
    SessionBoot = 11,
    HostHandoff = 12,
    PeerHandoff = 13,
    HostTransition = 14,
    HostReestablish = 15,
    HostDecline = 16,
    PeerReestablish = 17,
    PeerEstablish = 18,
    Election = 19,
    ElectionRefuse = 20,
    TimeSynchronize = 21,
    MembershipUpdate = 22,
    PeerProperties = 23,
    DelegateLeadership = 24,
    BootMachine = 25,
    PlayerAdd = 26,
    PlayerRefuse = 27,
    PlayerRemove = 28,
    PlayerProperties = 29,
    ParametersUpdate = 30,
    ParametersRequest = 31,
    Security = 32,
    ViewEstablishment = 33,
    PlayerAcknowledge = 34,
    SynchronousUpdate = 35,
    SynchronousPlaybackControl = 36,
    SynchronousActions = 37,
    SynchronousAcknowledge = 38,
    SynchronousJoinCatchup = 39,
    GameResults = 40,
    UpdateQueueElement = 41,
    GameStateSave = 42,
    EndGame = 43,
    UpdateQueueElementMarker = 44,
    IncidentPayload = 45,
    Test = 46,
    TestForceHostMachineName = 47,
}

impl NetworkMessageType {
    pub const COUNT: usize = 48;

    pub const fn from_raw(raw: u8) -> Option<Self> {
        if (raw as usize) < Self::COUNT {
            Some(NETWORK_MESSAGES[raw as usize].id)
        } else {
            None
        }
    }

    pub const fn spec(self) -> &'static NetworkMessageSpec {
        &NETWORK_MESSAGES[self as usize]
    }
}

/// Static CU4 metadata for one network message type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkMessageSpec {
    pub id: NetworkMessageType,
    pub name: &'static str,
    pub flags: u32,
    pub min_size: u32,
    pub max_size: u32,
    pub encode_rva: u32,
    pub decode_rva: u32,
    pub oob_handler_rva: Option<u32>,
    pub channel_handler_rva: Option<u32>,
}

impl NetworkMessageSpec {
    pub const fn delivery(&self) -> MessageDeliveryPath {
        match (self.oob_handler_rva, self.channel_handler_rva) {
            (Some(_), Some(_)) => MessageDeliveryPath::Both,
            (Some(_), None) => MessageDeliveryPath::OutOfBandOnly,
            (None, Some(_)) => MessageDeliveryPath::InChannelOnly,
            (None, None) => MessageDeliveryPath::UnusedInRelease,
        }
    }
}

use NetworkMessageType as M;

/// Complete 48-entry CU4 network message catalog (`0..=47`).
pub const NETWORK_MESSAGES: [NetworkMessageSpec; NetworkMessageType::COUNT] = [
    NetworkMessageSpec { id: M::ConnectRequest, name: "connect-request", flags: 0, min_size: 16, max_size: 16, encode_rva: 0x532ff0, decode_rva: 0x5330c0, oob_handler_rva: Some(0x52fcf8), channel_handler_rva: None },
    NetworkMessageSpec { id: M::ConnectRefuse, name: "connect-refuse", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533120, decode_rva: 0x5331d0, oob_handler_rva: Some(0x5316d9), channel_handler_rva: None },
    NetworkMessageSpec { id: M::ConnectEstablish, name: "connect-establish", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533220, decode_rva: 0x5332d0, oob_handler_rva: Some(0x531745), channel_handler_rva: Some(0x4cbc86) },
    NetworkMessageSpec { id: M::ConnectClosed, name: "connect-closed", flags: 0, min_size: 12, max_size: 12, encode_rva: 0x533320, decode_rva: 0x533410, oob_handler_rva: Some(0x531771), channel_handler_rva: None },
    NetworkMessageSpec { id: M::JoinRequest, name: "join-request", flags: 0, min_size: 912, max_size: 912, encode_rva: 0x533480, decode_rva: 0x533860, oob_handler_rva: Some(0x5303f3), channel_handler_rva: None },
    NetworkMessageSpec { id: M::PeerConnect, name: "peer-connect", flags: 0, min_size: 24, max_size: 24, encode_rva: 0x533c00, decode_rva: 0x533c80, oob_handler_rva: Some(0x530aad), channel_handler_rva: None },
    NetworkMessageSpec { id: M::JoinAbort, name: "join-abort", flags: 0, min_size: 24, max_size: 24, encode_rva: 0x533cf0, decode_rva: 0x533d70, oob_handler_rva: Some(0x530c04), channel_handler_rva: None },
    NetworkMessageSpec { id: M::JoinRefuse, name: "join-refuse", flags: 0, min_size: 12, max_size: 12, encode_rva: 0x533de0, decode_rva: 0x533e60, oob_handler_rva: Some(0x530e1d), channel_handler_rva: None },
    NetworkMessageSpec { id: M::LeaveSession, name: "leave-session", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533eb0, decode_rva: 0x533ec0, oob_handler_rva: Some(0x53167f), channel_handler_rva: Some(0x4c7d2a) },
    NetworkMessageSpec { id: M::LeaveAcknowledge, name: "leave-acknowledge", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533eb0, decode_rva: 0x533ec0, oob_handler_rva: Some(0x530ed4), channel_handler_rva: None },
    NetworkMessageSpec { id: M::SessionDisband, name: "session-disband", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533eb0, decode_rva: 0x533f00, oob_handler_rva: Some(0x530f38), channel_handler_rva: Some(0x4c7d98) },
    NetworkMessageSpec { id: M::SessionBoot, name: "session-boot", flags: 0, min_size: 10, max_size: 10, encode_rva: 0x533f40, decode_rva: 0x533fc0, oob_handler_rva: Some(0x530f56), channel_handler_rva: Some(0x4c7e06) },
    NetworkMessageSpec { id: M::HostHandoff, name: "host-handoff", flags: 0, min_size: 18, max_size: 18, encode_rva: 0x534020, decode_rva: 0x5340a0, oob_handler_rva: None, channel_handler_rva: Some(0x4c7e74) },
    NetworkMessageSpec { id: M::PeerHandoff, name: "peer-handoff", flags: 0, min_size: 18, max_size: 18, encode_rva: 0x534020, decode_rva: 0x5340a0, oob_handler_rva: None, channel_handler_rva: Some(0x4c7f9f) },
    NetworkMessageSpec { id: M::HostTransition, name: "host-transition", flags: 0, min_size: 16, max_size: 16, encode_rva: 0x534110, decode_rva: 0x534150, oob_handler_rva: None, channel_handler_rva: Some(0x4c80b3) },
    NetworkMessageSpec { id: M::HostReestablish, name: "host-reestablish", flags: 0, min_size: 44, max_size: 44, encode_rva: 0x5341b0, decode_rva: 0x534260, oob_handler_rva: Some(0x53110e), channel_handler_rva: Some(0x4c813f) },
    NetworkMessageSpec { id: M::HostDecline, name: "host-decline", flags: 0, min_size: 20, max_size: 20, encode_rva: 0x5342f0, decode_rva: 0x5343f0, oob_handler_rva: None, channel_handler_rva: Some(0x4c81c2) },
    NetworkMessageSpec { id: M::PeerReestablish, name: "peer-reestablish", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533eb0, decode_rva: 0x533f00, oob_handler_rva: None, channel_handler_rva: Some(0x4c825d) },
    NetworkMessageSpec { id: M::PeerEstablish, name: "peer-establish", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533eb0, decode_rva: 0x533f00, oob_handler_rva: None, channel_handler_rva: Some(0x4c830f) },
    NetworkMessageSpec { id: M::Election, name: "election", flags: 0, min_size: 228, max_size: 228, encode_rva: 0x534480, decode_rva: 0x5345c0, oob_handler_rva: Some(0x530f74), channel_handler_rva: Some(0x4c8490) },
    NetworkMessageSpec { id: M::ElectionRefuse, name: "election-refuse", flags: 0, min_size: 24, max_size: 24, encode_rva: 0x5346a0, decode_rva: 0x534770, oob_handler_rva: Some(0x530f92), channel_handler_rva: Some(0x4c84fe) },
    NetworkMessageSpec { id: M::TimeSynchronize, name: "time-synchronize", flags: 0, min_size: 28, max_size: 28, encode_rva: 0x5349f0, decode_rva: 0x534b50, oob_handler_rva: Some(0x530fb0), channel_handler_rva: None },
    NetworkMessageSpec { id: M::MembershipUpdate, name: "membership-update", flags: 0, min_size: 8464, max_size: 8464, encode_rva: 0x534c40, decode_rva: 0x5359f0, oob_handler_rva: None, channel_handler_rva: Some(0x4c856c) },
    NetworkMessageSpec { id: M::PeerProperties, name: "peer-properties", flags: 0, min_size: 296, max_size: 296, encode_rva: 0x535ea0, decode_rva: 0x535f40, oob_handler_rva: None, channel_handler_rva: Some(0x4c8c18) },
    NetworkMessageSpec { id: M::DelegateLeadership, name: "delegate-leadership", flags: 0, min_size: 16, max_size: 16, encode_rva: 0x536020, decode_rva: 0x536060, oob_handler_rva: None, channel_handler_rva: Some(0x4c8d00) },
    NetworkMessageSpec { id: M::BootMachine, name: "boot-machine", flags: 0, min_size: 18, max_size: 18, encode_rva: 0x5360c0, decode_rva: 0x536140, oob_handler_rva: None, channel_handler_rva: Some(0x4c8dba) },
    NetworkMessageSpec { id: M::PlayerAdd, name: "player-add", flags: 0, min_size: 136, max_size: 136, encode_rva: 0x5361b0, decode_rva: 0x5362d0, oob_handler_rva: None, channel_handler_rva: Some(0x4c8e82) },
    NetworkMessageSpec { id: M::PlayerRefuse, name: "player-refuse", flags: 0, min_size: 24, max_size: 24, encode_rva: 0x536390, decode_rva: 0x536470, oob_handler_rva: None, channel_handler_rva: Some(0x4c8ea7) },
    NetworkMessageSpec { id: M::PlayerRemove, name: "player-remove", flags: 0, min_size: 9, max_size: 9, encode_rva: 0x5364f0, decode_rva: 0x536570, oob_handler_rva: None, channel_handler_rva: Some(0x4c8f58) },
    NetworkMessageSpec { id: M::PlayerProperties, name: "player-properties", flags: 0, min_size: 136, max_size: 136, encode_rva: 0x5365d0, decode_rva: 0x536760, oob_handler_rva: None, channel_handler_rva: Some(0x4c900c) },
    NetworkMessageSpec { id: M::ParametersUpdate, name: "parameters-update", flags: 0, min_size: 6176, max_size: 6176, encode_rva: 0x536930, decode_rva: 0x536bf0, oob_handler_rva: None, channel_handler_rva: Some(0x4c90fe) },
    NetworkMessageSpec { id: M::ParametersRequest, name: "parameters-request", flags: 0, min_size: 6168, max_size: 6168, encode_rva: 0x537010, decode_rva: 0x5370f0, oob_handler_rva: None, channel_handler_rva: Some(0x4c919d) },
    NetworkMessageSpec { id: M::Security, name: "security", flags: 0, min_size: 56, max_size: 56, encode_rva: 0x534800, decode_rva: 0x534940, oob_handler_rva: None, channel_handler_rva: Some(0x4c934f) },
    NetworkMessageSpec { id: M::ViewEstablishment, name: "view-establishment", flags: 0, min_size: 100, max_size: 100, encode_rva: 0x537260, decode_rva: 0x537590, oob_handler_rva: None, channel_handler_rva: Some(0x4c9578) },
    NetworkMessageSpec { id: M::PlayerAcknowledge, name: "player-acknowledge", flags: 0, min_size: 136, max_size: 136, encode_rva: 0x5376f0, decode_rva: 0x5377b0, oob_handler_rva: None, channel_handler_rva: Some(0x4c982d) },
    NetworkMessageSpec { id: M::SynchronousUpdate, name: "synchronous-update", flags: 0, min_size: 43872, max_size: 43872, encode_rva: 0x5379a0, decode_rva: 0x537ab0, oob_handler_rva: None, channel_handler_rva: Some(0x4c99a2) },
    NetworkMessageSpec { id: M::SynchronousPlaybackControl, name: "synchronous-playback-control", flags: 0, min_size: 12, max_size: 12, encode_rva: 0x537f90, decode_rva: 0x5380c0, oob_handler_rva: None, channel_handler_rva: Some(0x4c9a18) },
    NetworkMessageSpec { id: M::SynchronousActions, name: "synchronous-actions", flags: 0, min_size: 720, max_size: 720, encode_rva: 0x538150, decode_rva: 0x538270, oob_handler_rva: None, channel_handler_rva: Some(0x4c9b57) },
    NetworkMessageSpec { id: M::SynchronousAcknowledge, name: "synchronous-acknowledge", flags: 0, min_size: 4, max_size: 4, encode_rva: 0x538450, decode_rva: 0x538490, oob_handler_rva: None, channel_handler_rva: Some(0x4c9b79) },
    NetworkMessageSpec { id: M::SynchronousJoinCatchup, name: "synchronous-join-catchup", flags: 0, min_size: 32, max_size: 32, encode_rva: 0x5384e0, decode_rva: 0x538690, oob_handler_rva: None, channel_handler_rva: Some(0x4c9bc1) },
    NetworkMessageSpec { id: M::GameResults, name: "game-results", flags: 0, min_size: 49336, max_size: 49336, encode_rva: 0x538880, decode_rva: 0x5388d0, oob_handler_rva: None, channel_handler_rva: Some(0x4c9cba) },
    NetworkMessageSpec { id: M::UpdateQueueElement, name: "update-queue-element", flags: 0, min_size: 4, max_size: 65536, encode_rva: 0x537840, decode_rva: 0x5378a0, oob_handler_rva: None, channel_handler_rva: Some(0x4cbc9a) },
    NetworkMessageSpec { id: M::GameStateSave, name: "game-state-save", flags: 0, min_size: 4, max_size: 4, encode_rva: 0x537920, decode_rva: 0x537960, oob_handler_rva: None, channel_handler_rva: Some(0x4cbbb8) },
    NetworkMessageSpec { id: M::EndGame, name: "end-game", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x533eb0, decode_rva: 0x533ec0, oob_handler_rva: Some(0x53169d), channel_handler_rva: None },
    NetworkMessageSpec { id: M::UpdateQueueElementMarker, name: "update-queue-element", flags: 2, min_size: 0, max_size: 0, encode_rva: 0x006130, decode_rva: 0x067550, oob_handler_rva: None, channel_handler_rva: Some(0x4cbc62) },
    NetworkMessageSpec { id: M::IncidentPayload, name: "incident-payload", flags: 0, min_size: 716, max_size: 716, encode_rva: 0x538990, decode_rva: 0x538b00, oob_handler_rva: None, channel_handler_rva: Some(0x4cba50) },
    NetworkMessageSpec { id: M::Test, name: "test", flags: 0, min_size: 8, max_size: 8, encode_rva: 0x538bc0, decode_rva: 0x538c70, oob_handler_rva: None, channel_handler_rva: None },
    NetworkMessageSpec { id: M::TestForceHostMachineName, name: "test_force_host_machine_name", flags: 0, min_size: 65, max_size: 65, encode_rva: 0x538cc0, decode_rva: 0x538d70, oob_handler_rva: None, channel_handler_rva: None },
];

/// Wire payload of message `3` (`connect-closed`, 12 bytes in memory:
/// remote channel ID, local channel ID, and close reason).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ConnectClosedMessage {
    pub remote_identifier: u32,
    pub local_identifier: u32,
    pub closure_reason: u32,
}

impl ConnectClosedMessage {
    /// Encodes `connect-closed` (32-bit remote ID, 32-bit local ID, 5-bit reason).
    pub fn encode(&self, writer: &mut BitWriter) -> Result<()> {
        writer.write_u32(self.remote_identifier, 32)?;
        writer.write_u32(self.local_identifier, 32)?;
        writer.write_u32(self.closure_reason, 5)?;
        Ok(())
    }

    /// Decodes `connect-closed` written by [`Self::encode`].
    pub fn decode(reader: &mut BitReader<'_>) -> Result<Self> {
        let remote_identifier = reader.read_u32(32)?;
        let local_identifier = reader.read_u32(32)?;
        let closure_reason = reader.read_u32(5)?;
        Ok(Self {
            remote_identifier,
            local_identifier,
            closure_reason,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_catalog_has_48_contiguous_entries() {
        for (idx, spec) in NETWORK_MESSAGES.iter().enumerate() {
            assert_eq!(spec.id as usize, idx);
            assert_eq!(NetworkMessageType::from_raw(idx as u8), Some(spec.id));
            assert!(spec.min_size <= spec.max_size);
        }
        assert_eq!(NetworkMessageType::from_raw(48), None);
        assert_eq!(M::ConnectClosed.spec().delivery(), MessageDeliveryPath::OutOfBandOnly);
        assert_eq!(M::MembershipUpdate.spec().delivery(), MessageDeliveryPath::InChannelOnly);
        assert_eq!(M::Election.spec().delivery(), MessageDeliveryPath::Both);
        assert_eq!(M::Test.spec().delivery(), MessageDeliveryPath::UnusedInRelease);
    }

    #[test]
    fn connect_closed_roundtrip() {
        let msg = ConnectClosedMessage {
            remote_identifier: 0x1234_5678,
            local_identifier: 0x9abc_def0,
            closure_reason: 17,
        };
        let mut w = BitWriter::new();
        msg.encode(&mut w).unwrap();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(ConnectClosedMessage::decode(&mut r).unwrap(), msg);
    }
}
