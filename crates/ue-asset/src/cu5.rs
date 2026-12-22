//! Native struct layouts that CU5 changed or added since the bundled usmap,
//! which was dumped from CU3.
//!
//! Read out of the CU5 executable's own compiled-in reflection tables (each
//! struct's parameter block lists its properties in declaration order, which
//! is schema-slot order), build 1174353. Of the native structs the shipped
//! data tables use as rows, these are the only ones whose layout differs.
//! Drop this once a CU5 usmap is bundled.

use crate::usmap::{Prop, PropType, Schema};
use crate::Usmap;

/// Put the CU5 layouts over the CU3 ones.
pub fn apply(usmap: &mut Usmap) {
    use PropType as T;
    let of = |name: &str| T::Struct(name.to_string());
    let mut put = |name: &str, base: Option<&str>, members: Vec<(&str, PropType)>| {
        let props: Vec<Prop> = members
            .into_iter()
            .enumerate()
            .map(|(i, (name, ty))| Prop {
                schema_index: i as u16,
                array_dim: 1,
                name: name.to_string(),
                ty,
            })
            .collect();
        usmap.structs.insert(
            name.to_string(),
            Schema {
                name: name.to_string(),
                super_name: base.map(str::to_string),
                prop_count: props.len() as u16,
                props,
            },
        );
    };
    let row = Some("TableRowBase");
    put(
        "BlamCustomizationAreaSelections",
        None,
        [
            "Helmet",
            "LeftShoulder",
            "RightShoulder",
            "Chest",
            "Wrist",
            "Utility",
            "Kneepads",
        ]
        .map(|n| (n, T::Name))
        .to_vec(),
    );
    put(
        "BlamCustomizationDataTableRow",
        row,
        vec![
            ("CustomizationName", of("GameplayTag")),
            ("PackageName", of("GameplayTag")),
            ("bUsePerAreaPermutations", T::Bool),
            ("ModelVariantName", T::Str),
            ("PerAreaSelections", of("BlamCustomizationAreaSelections")),
            ("UIName", T::Text),
            ("UIDescription", T::Text),
            ("UIPreviewImage", T::SoftObject),
        ],
    );
    put(
        "CustomizationEntitlementRow",
        row,
        vec![
            ("SteamCode", T::Str),
            ("SteamStoreCode", T::Str),
            ("XboxCode", T::Str),
            ("XboxStoreCode", T::Str),
            ("PSNCode", T::Str),
            ("PSNStoreCode", T::Str),
            ("WaypointEntitlementName", T::Str),
            ("ChallengeMasteryId", T::Name),
            ("RequiredPackageName", of("GameplayTag")),
        ],
    );
    put(
        "MeteoriteArmorColorChoice",
        row,
        vec![
            ("ArmorSet", of("GameplayTag")),
            ("Skin", of("DataTableRowHandle")),
            ("DisplayName", T::Text),
            ("SwatchColor", of("LinearColor")),
            ("SortOrder", T::Int),
        ],
    );
    put(
        "BlamScenarioDataTableRow",
        row,
        vec![
            ("UnrealLevel", T::SoftObject),
            ("ScenarioName", T::Str),
            ("MapGuid", of("Guid")),
            ("MissionTitle", T::Text),
            ("TelemetryMissionTitle", T::Str),
            ("MissionDescription", T::Text),
            ("MissionPreviewImage", T::SoftObject),
            ("InsertionPointsDataAsset", T::Object),
            ("MetagameDataAsset", T::Object),
            ("ProgressionUnlockTag", of("GameplayTag")),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_customization_row_gains_its_per_area_members() {
        let mut usmap = Usmap::default();
        apply(&mut usmap);
        let slot = |s: u16| {
            let (_, p) = usmap.resolve("BlamCustomizationDataTableRow", s).unwrap();
            (p.name.as_str(), &p.ty)
        };
        assert_eq!(slot(2), ("bUsePerAreaPermutations", &PropType::Bool));
        let PropType::Struct(areas) = slot(4).1 else {
            panic!("slot 4 is {:?}", slot(4));
        };
        assert_eq!(usmap.total_slots(areas), 7);
        assert_eq!(slot(7).0, "UIPreviewImage");
    }
}
