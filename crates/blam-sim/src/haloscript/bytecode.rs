//! Compiled CU4 binary HaloScript syntax-node (`HsSyntaxNode`, `0x18` B)
//! table loader and [`HsExpr`] AST decoder for [`HsVm`] (`scnr+0x498` /
//! `0x10c36e0`, `docs/engine_haloscript.md`).

use std::collections::HashSet;

use crate::haloscript::{
    hs_node_flags, HsExpr, HsScriptType, HsSyntaxNode, HsValue, HsVm, HS_SYNTAX_NODE_MAX,
    HS_SYNTAX_NODE_SIZE,
};
use crate::{Result, SimError};

/// Filler half-word left in freed `hs_syntax_datum` slots in shipped tags (`0xBABA`).
pub const HS_FREE_SLOT_FILL: u16 = 0xBABA;

/// Maximum AST recursion depth while decoding binary syntax trees.
pub const HS_BINARY_MAX_DEPTH: usize = 64;

/// 32-bit handle referencing one slot in a CU4 `hs_syntax_datum` table:
/// low 16 bits = slot index, high 16 bits = generation counter (`0xFFFF_FFFF` = null).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HsBinaryHandle(pub u32);

impl HsBinaryHandle {
    pub const NULL: Self = Self(u32::MAX);

    pub const fn new(index: u16, generation: u16) -> Self {
        Self(((generation as u32) << 16) | (index as u32))
    }

    pub const fn index(self) -> usize {
        (self.0 & 0xffff) as usize
    }

    pub const fn generation(self) -> u16 {
        (self.0 >> 16) as u16
    }

    pub const fn is_null(self) -> bool {
        self.0 == u32::MAX
    }
}

/// Classification of one [`HsSyntaxNode`] from its `+0x06` flag bitfield.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HsNodeKind {
    Group,
    Expression,
    ScriptReference,
    GlobalsReference,
    ParameterReference,
    Unknown(u16),
}

impl HsNodeKind {
    /// Classifies `flags` (`+0x06`) matching CU4's compiled `hs_syntax_datum` conventions.
    /// Accepts both permanent tag nodes (`8, 9, 10, 13, 29`) and transient console nodes
    /// (`0, 1, 2, 5, 21`) while rejecting invalid bit combinations as `Unknown`.
    pub const fn from_flags(flags: u16) -> Self {
        match flags & !hs_node_flags::PERMANENT {
            0 => Self::Group,
            1 => Self::Expression,
            2 => Self::ScriptReference,
            5 => Self::GlobalsReference,
            21 => Self::ParameterReference,
            _ => Self::Unknown(flags),
        }
    }
}

/// Metadata for one compiled script entry in a scenario `scripts` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsBinaryScriptMeta {
    pub name: String,
    pub script_type: HsScriptType,
    pub return_type: u16,
    pub root: HsBinaryHandle,
    pub param_names: Vec<String>,
}

/// Parsed CU4 binary `hs_syntax_datum` table paired with `script string data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HsSyntaxTable {
    pub nodes: Vec<HsSyntaxNode>,
    pub string_data: Vec<u8>,
}

impl HsSyntaxTable {
    /// Parses a contiguous little-endian `0x18`-byte `HsSyntaxNode` buffer (`scnr+0x498`).
    pub fn from_raw_bytes(node_bytes: &[u8], string_data: Vec<u8>) -> Result<Self> {
        if !node_bytes.len().is_multiple_of(HS_SYNTAX_NODE_SIZE) {
            return Err(SimError::InvalidPacketField {
                field: "hs_syntax_node_bytes_len",
                value: node_bytes.len() as u64,
            });
        }
        let count = node_bytes.len() / HS_SYNTAX_NODE_SIZE;
        if count > HS_SYNTAX_NODE_MAX {
            return Err(SimError::InvalidPacketField {
                field: "hs_syntax_node_count",
                value: count as u64,
            });
        }
        let mut nodes = Vec::with_capacity(count);
        for chunk in node_bytes.chunks_exact(HS_SYNTAX_NODE_SIZE) {
            let u16at = |o: usize| u16::from_le_bytes([chunk[o], chunk[o + 1]]);
            let u32at = |o: usize| u32::from_le_bytes([chunk[o], chunk[o + 1], chunk[o + 2], chunk[o + 3]]);
            nodes.push(HsSyntaxNode {
                generation: u16at(0),
                opcode: u16at(2),
                value_type: u16at(4),
                flags: u16at(6),
                next_sibling: u32at(8),
                string_offset: u32at(12),
                data: u32at(16),
                line_number: u16at(20),
                reserved: u16at(22),
            });
        }
        Ok(Self { nodes, string_data })
    }

    /// Serializes a single [`HsSyntaxNode`] to its exact 24-byte (`0x18` B) little-endian wire layout.
    pub fn encode_node(node: &HsSyntaxNode) -> [u8; HS_SYNTAX_NODE_SIZE] {
        let mut out = [0u8; HS_SYNTAX_NODE_SIZE];
        out[0..2].copy_from_slice(&node.generation.to_le_bytes());
        out[2..4].copy_from_slice(&node.opcode.to_le_bytes());
        out[4..6].copy_from_slice(&node.value_type.to_le_bytes());
        out[6..8].copy_from_slice(&node.flags.to_le_bytes());
        out[8..12].copy_from_slice(&node.next_sibling.to_le_bytes());
        out[12..16].copy_from_slice(&node.string_offset.to_le_bytes());
        out[16..20].copy_from_slice(&node.data.to_le_bytes());
        out[20..22].copy_from_slice(&node.line_number.to_le_bytes());
        out[22..24].copy_from_slice(&node.reserved.to_le_bytes());
        out
    }

    /// Returns true if `node` is a freed `0xBABA`-filled slot or zero-generation slot.
    pub const fn is_free_node(node: &HsSyntaxNode) -> bool {
        node.generation == 0 || (node.opcode == HS_FREE_SLOT_FILL && node.flags == HS_FREE_SLOT_FILL)
    }

    /// Resolves `handle` checking bounds, free-slot sentinel, and generation match.
    pub fn get(&self, handle: HsBinaryHandle) -> Option<&HsSyntaxNode> {
        if handle.is_null() {
            return None;
        }
        let node = self.nodes.get(handle.index())?;
        if Self::is_free_node(node) || node.generation != handle.generation() {
            return None;
        }
        Some(node)
    }

    /// Reads a NUL-terminated UTF-8 string from `string_data` at `offset`.
    pub fn string_at(&self, offset: u32) -> &str {
        let start = offset as usize;
        let Some(rest) = self.string_data.get(start..) else {
            return "";
        };
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        std::str::from_utf8(&rest[..end]).unwrap_or("")
    }

    /// Decodes a compiled CU4 binary syntax subtree rooted at `root` into an [`HsExpr`] AST
    /// executable by [`HsVm`], enforcing per-chain cycle detection, max nesting depth
    /// [`HS_BINARY_MAX_DEPTH`], and a global decoded-node budget (`self.nodes.len().max(1)`).
    pub fn decode_expr(
        &self,
        root: HsBinaryHandle,
        script_names: &[String],
        global_names: &[String],
        param_names: &[String],
    ) -> Result<HsExpr> {
        let mut remaining_budget = self.nodes.len().max(1);
        self.decode_expr_inner(
            root,
            script_names,
            global_names,
            param_names,
            0,
            &mut remaining_budget,
        )
    }

    fn decode_expr_inner(
        &self,
        handle: HsBinaryHandle,
        script_names: &[String],
        global_names: &[String],
        param_names: &[String],
        depth: usize,
        remaining_budget: &mut usize,
    ) -> Result<HsExpr> {
        if depth > HS_BINARY_MAX_DEPTH {
            return Err(SimError::InvalidPacketField {
                field: "hs_syntax_depth",
                value: depth as u64,
            });
        }
        if *remaining_budget == 0 {
            return Err(SimError::InvalidPacketField {
                field: "hs_syntax_node_budget",
                value: u64::from(handle.0),
            });
        }
        *remaining_budget -= 1;

        let node = self.get(handle).ok_or(SimError::InvalidPacketField {
            field: "hs_syntax_handle",
            value: u64::from(handle.0),
        })?;
        match HsNodeKind::from_flags(node.flags) {
            HsNodeKind::Group | HsNodeKind::ScriptReference => {
                let mut items = Vec::new();
                let mut cur = HsBinaryHandle(node.data);
                let mut seen_siblings = HashSet::new();
                while !cur.is_null() {
                    if cur.0 == handle.0 || !seen_siblings.insert(cur.0) {
                        return Err(SimError::InvalidPacketField {
                            field: "hs_syntax_cycle",
                            value: u64::from(cur.0),
                        });
                    }
                    let child = self.get(cur).ok_or(SimError::InvalidPacketField {
                        field: "hs_syntax_child",
                        value: u64::from(cur.0),
                    })?;
                    items.push(self.decode_expr_inner(
                        cur,
                        script_names,
                        global_names,
                        param_names,
                        depth + 1,
                        remaining_budget,
                    )?);
                    cur = HsBinaryHandle(child.next_sibling);
                }
                if HsNodeKind::from_flags(node.flags) == HsNodeKind::ScriptReference {
                    if let Some(sname) = script_names.get(usize::from(node.opcode)) {
                        // Ensure callee symbol matches scenario script table if first child is missing
                        if items.is_empty() {
                            items.push(HsExpr::Symbol(sname.clone()));
                        } else if let HsExpr::Symbol(first) = &items[0] {
                            if first.is_empty() {
                                items[0] = HsExpr::Symbol(sname.clone());
                            }
                        }
                    }
                }
                Ok(HsExpr::List(items))
            }
            HsNodeKind::GlobalsReference => {
                let name = self.string_at(node.string_offset);
                if !name.is_empty() {
                    Ok(HsExpr::Symbol(name.to_string()))
                } else if let Some(g) = global_names.get(node.data as usize) {
                    Ok(HsExpr::Symbol(g.clone()))
                } else {
                    Err(SimError::InvalidPacketField {
                        field: "hs_global_index",
                        value: u64::from(node.data),
                    })
                }
            }
            HsNodeKind::ParameterReference => {
                let name = self.string_at(node.string_offset);
                if !name.is_empty() {
                    Ok(HsExpr::Symbol(name.to_string()))
                } else if let Some(p) = param_names.get(node.data as usize) {
                    Ok(HsExpr::Symbol(p.clone()))
                } else {
                    Err(SimError::InvalidPacketField {
                        field: "hs_param_index",
                        value: u64::from(node.data),
                    })
                }
            }
            HsNodeKind::Expression => {
                // Value type IDs match CU4 `HS_VALUE_TYPES` (`0x9aa1c0`)
                match node.value_type {
                    // 1 = special_form, 2 = function_name, 10 = script
                    1 | 2 | 10 => Ok(HsExpr::Symbol(self.string_at(node.string_offset).to_string())),
                    // 4 = void
                    4 => Ok(HsExpr::Literal(HsValue::Void)),
                    // 5 = boolean (shipped CU4 tags write 0xFFFF_FF00 = false, 0xFFFF_FF01 = true)
                    5 => Ok(HsExpr::Literal(HsValue::Bool((node.data & 0xff) != 0))),
                    // 6 = real
                    6 => {
                        let f = f32::from_bits(node.data);
                        Ok(HsExpr::Literal(HsValue::Real(if f.is_finite() { f } else { 0.0 })))
                    }
                    // 7 = short
                    7 => Ok(HsExpr::Literal(HsValue::Short(node.data as i16))),
                    // 8 = long
                    8 => Ok(HsExpr::Literal(HsValue::Long(node.data as i32))),
                    // 9 = string
                    9 => Ok(HsExpr::Literal(HsValue::String(
                        self.string_at(node.string_offset).to_string(),
                    ))),
                    // Any other named reference (trigger_volume, device_group, object, etc.)
                    _ => {
                        let text = self.string_at(node.string_offset);
                        if !text.is_empty() {
                            Ok(HsExpr::Literal(HsValue::String(text.to_string())))
                        } else {
                            Ok(HsExpr::Literal(HsValue::Handle(node.data)))
                        }
                    }
                }
            }
            HsNodeKind::Unknown(raw) => Err(SimError::InvalidPacketField {
                field: "hs_node_flags",
                value: u64::from(raw),
            }),
        }
    }

    /// Decodes all `scripts` from this compiled binary table and registers them into `vm`.
    pub fn load_scripts_into_vm(
        &self,
        scripts: &[HsBinaryScriptMeta],
        global_names: &[String],
        vm: &mut HsVm,
    ) -> Result<usize> {
        let script_names: Vec<String> = scripts.iter().map(|s| s.name.clone()).collect();
        let mut loaded = 0usize;
        for meta in scripts {
            let expr = self.decode_expr(meta.root, &script_names, global_names, &meta.param_names)?;
            let body = match expr {
                // If root is `(begin e1 e2 ...)`, unwrap body statements cleanly
                HsExpr::List(ref items)
                    if matches!(items.first(), Some(HsExpr::Symbol(s)) if s.eq_ignore_ascii_case("begin")) =>
                {
                    items[1..].to_vec()
                }
                other => vec![other],
            };
            vm.register_script(meta.name.clone(), meta.script_type, body);
            loaded += 1;
        }
        Ok(loaded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::haloscript::NullHsHost;

    #[test]
    fn binary_hs_syntax_table_decodes_and_executes_in_hs_vm() {
        // String table: "set\0" @0, "score\0" @4, "+\0" @10
        let strings = b"set\0score\0+\0".to_vec();
        let perm = hs_node_flags::PERMANENT;
        let prim = hs_node_flags::PERMANENT | hs_node_flags::PRIMITIVE;
        let glob = hs_node_flags::PERMANENT | hs_node_flags::PRIMITIVE | hs_node_flags::VARIABLE;

        // AST: (set score (+ score 5))
        // 0: Group (set score <node 3>)
        // 1: Expression fn "set" -> next 2
        // 2: GlobalsRef "score" -> next 3
        // 3: Group (+ score 5) -> next NULL
        // 4: Expression fn "+" -> next 5
        // 5: GlobalsRef "score" -> next 6
        // 6: Expression long 5 -> next NULL
        // 7: Freed 0xBABA slot
        let nodes = [
            HsSyntaxNode {
                generation: 1,
                opcode: 0,
                value_type: 4,
                flags: perm,
                next_sibling: u32::MAX,
                string_offset: 0,
                data: HsBinaryHandle::new(1, 2).0,
                line_number: 1,
                reserved: 0,
            },
            HsSyntaxNode {
                generation: 2,
                opcode: 0,
                value_type: 2,
                flags: prim,
                next_sibling: HsBinaryHandle::new(2, 3).0,
                string_offset: 0, // "set"
                data: 0,
                line_number: 1,
                reserved: 0,
            },
            HsSyntaxNode {
                generation: 3,
                opcode: 0,
                value_type: 8,
                flags: glob,
                next_sibling: HsBinaryHandle::new(3, 4).0,
                string_offset: 4, // "score"
                data: 0,
                line_number: 1,
                reserved: 0,
            },
            HsSyntaxNode {
                generation: 4,
                opcode: 10,
                value_type: 8,
                flags: perm,
                next_sibling: u32::MAX,
                string_offset: 0,
                data: HsBinaryHandle::new(4, 5).0,
                line_number: 1,
                reserved: 0,
            },
            HsSyntaxNode {
                generation: 5,
                opcode: 10,
                value_type: 2,
                flags: prim,
                next_sibling: HsBinaryHandle::new(5, 6).0,
                string_offset: 10, // "+"
                data: 0,
                line_number: 1,
                reserved: 0,
            },
            HsSyntaxNode {
                generation: 6,
                opcode: 0,
                value_type: 8,
                flags: glob,
                next_sibling: HsBinaryHandle::new(6, 7).0,
                string_offset: 4, // "score"
                data: 0,
                line_number: 1,
                reserved: 0,
            },
            HsSyntaxNode {
                generation: 7,
                opcode: 0,
                value_type: 8,
                flags: prim,
                next_sibling: u32::MAX,
                string_offset: 0,
                data: 5,
                line_number: 1,
                reserved: 0,
            },
            HsSyntaxNode {
                generation: 0,
                opcode: HS_FREE_SLOT_FILL,
                value_type: HS_FREE_SLOT_FILL,
                flags: HS_FREE_SLOT_FILL,
                next_sibling: u32::MAX,
                string_offset: 0,
                data: 0,
                line_number: 0,
                reserved: 0,
            },
        ];

        let mut raw = Vec::new();
        for n in &nodes {
            raw.extend_from_slice(&HsSyntaxTable::encode_node(n));
        }
        let table = HsSyntaxTable::from_raw_bytes(&raw, strings).unwrap();
        assert!(table.get(HsBinaryHandle::new(7, 0)).is_none());
        assert!(table.get(HsBinaryHandle::new(0, 99)).is_none()); // generation mismatch

        let mut vm = HsVm::default();
        vm.set_global("score", HsValue::Long(10));
        let loaded = table
            .load_scripts_into_vm(
                &[HsBinaryScriptMeta {
                    name: "bump_score".into(),
                    script_type: HsScriptType::Startup,
                    return_type: 4,
                    root: HsBinaryHandle::new(0, 1),
                    param_names: vec![],
                }],
                &["score".into()],
                &mut vm,
            )
            .unwrap();
        assert_eq!(loaded, 1);

        let mut host = NullHsHost;
        vm.step_threads(1, &mut host);
        assert_eq!(vm.get_global("score"), Some(&HsValue::Real(15.0)));
    }
}
