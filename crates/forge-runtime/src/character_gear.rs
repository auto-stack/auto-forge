//! Character Foundry recipes (`ForgeCharacterDoc`), Wardrobe/Gear registry
//! (`ForgeItemRegistryDoc` + `agp::gameplay2d::inventory::ItemRegistry`),
//! layered 64x64 pixel-art atlas synthesis, and `PaperDollRig::compose` rendering.

pub use agp::gameplay2d::inventory::{ItemDef, ItemQuality, ItemRegistry};
pub use agp::render2d::anim2d::{
    AnimSample, FacingDir, PaperDollLayer, PaperDollRig, PaperDollSlot,
};
use agp::render2d::sprite_fx::SpriteEffect;
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const CHAR_DOC_SCHEMA: &str = "autoforge.char2d.v1";
pub const GEAR_REGISTRY_SCHEMA: &str = "autoforge.gear2d.v1";
pub const DEFAULT_CHAR_REL: &str = "assets/characters/hero.char.json";
pub const DEFAULT_ITEM_REGISTRY_REL: &str = "assets/items/registry.json";
pub const DEFAULT_PAPERDOLL_ATLAS_REL: &str = "assets/sprites/paperdoll_layers.png";
pub const PAPERDOLL_CELL_SIZE: u32 = 64;
pub const PAPERDOLL_FRAMES: u32 = 4;
pub const PAPERDOLL_ROWS: u32 = 7;

pub const SKIN_PALETTE: [[u8; 3]; 5] = [
    [252, 224, 200], // Fair
    [240, 198, 160], // Warm
    [214, 164, 120], // Tan
    [164, 112, 74],  // Bronze
    [108, 70, 48],   // Deep
];

pub const HAIR_PALETTE: [[u8; 3]; 6] = [
    [40, 34, 44],    // Obsidian
    [116, 68, 40],   // Chestnut
    [224, 178, 72],  // Blonde
    [192, 62, 54],   // Crimson
    [68, 148, 232],  // Azure
    [218, 224, 236], // Silver
];

pub const EYE_PALETTE: [[u8; 3]; 5] = [
    [48, 132, 224], // Cobalt
    [64, 176, 108], // Emerald
    [224, 152, 44], // Amber
    [172, 72, 204], // Violet
    [212, 54, 62],  // Ruby
];

pub const GEAR_TINT_PALETTE: [(&str, [f32; 4]); 6] = [
    ("Steel", [0.80, 0.84, 0.90, 1.0]),
    ("Cobalt", [0.34, 0.62, 0.96, 1.0]),
    ("Crimson", [0.92, 0.30, 0.32, 1.0]),
    ("Emerald", [0.30, 0.82, 0.54, 1.0]),
    ("Gold", [0.98, 0.80, 0.28, 1.0]),
    ("Obsidian", [0.38, 0.34, 0.48, 1.0]),
];

#[derive(Clone, Copy, Debug)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() % (bound as u64)) as usize
        }
    }

    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }
}

fn fnv1a_hash(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterAppearance {
    pub seed: u64,
    pub name: String,
    pub face_style: u8,
    pub hair_style: u8,
    pub skin_tone: u8,
    pub hair_color: u8,
    pub eye_color: u8,
    pub body_build: u8,
    pub height_scale: f32,
}

impl Default for CharacterAppearance {
    fn default() -> Self {
        Self {
            seed: 42,
            name: "Aria".to_string(),
            face_style: 0,
            hair_style: 1,
            skin_tone: 1,
            hair_color: 2,
            eye_color: 0,
            body_build: 1,
            height_scale: 1.0,
        }
    }
}

impl CharacterAppearance {
    pub fn skin_rgba(&self) -> [u8; 3] {
        SKIN_PALETTE[(self.skin_tone as usize) % SKIN_PALETTE.len()]
    }

    pub fn hair_rgba(&self) -> [u8; 3] {
        HAIR_PALETTE[(self.hair_color as usize) % HAIR_PALETTE.len()]
    }

    pub fn eye_rgba(&self) -> [u8; 3] {
        EYE_PALETTE[(self.eye_color as usize) % EYE_PALETTE.len()]
    }

    pub fn face_label(&self) -> &'static str {
        match self.face_style % 4 {
            0 => "Calm",
            1 => "Brave",
            2 => "Cheer",
            _ => "Fierce",
        }
    }

    pub fn hair_label(&self) -> &'static str {
        match self.hair_style % 5 {
            0 => "Short",
            1 => "Spiky",
            2 => "Long",
            3 => "Bob",
            _ => "Ponytail",
        }
    }

    pub fn build_label(&self) -> &'static str {
        match self.body_build % 3 {
            0 => "Slim",
            1 => "Standard",
            _ => "Stout",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GearSlot {
    Head,
    Armor,
    Cape,
    MainHand,
    OffHand,
}

impl GearSlot {
    pub const fn all() -> [Self; 5] {
        [
            Self::Head,
            Self::Armor,
            Self::Cape,
            Self::MainHand,
            Self::OffHand,
        ]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Head => "Head",
            Self::Armor => "Armor",
            Self::Cape => "Cape",
            Self::MainHand => "MainHand",
            Self::OffHand => "OffHand",
        }
    }

    pub const fn paperdoll_slot(self) -> PaperDollSlot {
        match self {
            Self::Cape => PaperDollSlot::Pants,
            Self::Armor => PaperDollSlot::Shirt,
            Self::Head => PaperDollSlot::Hat,
            Self::OffHand | Self::MainHand => PaperDollSlot::Tool,
        }
    }

    pub const fn layer_row(self) -> u32 {
        match self {
            Self::Cape => 0,
            Self::Armor => 2,
            Self::Head => 4,
            Self::OffHand => 5,
            Self::MainHand => 6,
        }
    }

    pub const fn z_order(self) -> i32 {
        match self {
            Self::Cape => -10,
            Self::Armor => 20,
            Self::Head => 50,
            Self::OffHand => 55,
            Self::MainHand => 60,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GearStats {
    pub atk: i32,
    pub def: i32,
    pub spd: i32,
    pub hp: i32,
    pub crit_pct: u8,
}

impl GearStats {
    pub fn accumulate(&mut self, other: &Self) {
        self.atk += other.atk;
        self.def += other.def;
        self.spd += other.spd;
        self.hp += other.hp;
        self.crit_pct = self.crit_pct.saturating_add(other.crit_pct).min(100);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GearItemDef {
    pub item: ItemDef,
    pub slot: GearSlot,
    pub quality: ItemQuality,
    pub visual_style: u8,
    pub tint: [f32; 4],
    pub stats: GearStats,
    #[serde(default)]
    pub affixes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForgeItemRegistryDoc {
    pub schema: String,
    pub items: Vec<GearItemDef>,
}

impl Default for ForgeItemRegistryDoc {
    fn default() -> Self {
        Self::default_starter()
    }
}

#[allow(clippy::too_many_arguments)]
fn starter_item(
    id: &str,
    name: &str,
    slot: GearSlot,
    quality: ItemQuality,
    visual_style: u8,
    tint: [f32; 4],
    stats: GearStats,
    affix: &str,
) -> GearItemDef {
    let sell_price = ((stats.atk.max(0) + stats.def.max(0) + stats.spd.max(0)) as u32 * 4) + 25;
    GearItemDef {
        item: ItemDef {
            id: id.to_string(),
            name: name.to_string(),
            max_stack: 1,
            sell_price,
            edible: false,
            tool_kind: Some(slot.label().to_ascii_lowercase()),
            category: agp::gameplay2d::inventory::ItemCategory::Equipment,
            description: String::new(),
            buy_price: 0,
            consumable: None,
        },
        slot,
        quality,
        visual_style,
        tint,
        stats,
        affixes: if affix.is_empty() {
            Vec::new()
        } else {
            vec![affix.to_string()]
        },
    }
}

impl ForgeItemRegistryDoc {
    pub fn default_starter() -> Self {
        let items = vec![
            // Head
            starter_item(
                "helm_iron",
                "Iron Barbute",
                GearSlot::Head,
                ItemQuality::Normal,
                0,
                GEAR_TINT_PALETTE[0].1,
                GearStats {
                    atk: 0,
                    def: 6,
                    spd: -1,
                    hp: 15,
                    crit_pct: 1,
                },
                "+6 Guard",
            ),
            starter_item(
                "hood_ranger",
                "Verdant Hood",
                GearSlot::Head,
                ItemQuality::Silver,
                1,
                GEAR_TINT_PALETTE[3].1,
                GearStats {
                    atk: 2,
                    def: 3,
                    spd: 4,
                    hp: 10,
                    crit_pct: 5,
                },
                "+5% Crit",
            ),
            starter_item(
                "crown_sun",
                "Solar Circlet",
                GearSlot::Head,
                ItemQuality::Gold,
                2,
                GEAR_TINT_PALETTE[4].1,
                GearStats {
                    atk: 4,
                    def: 5,
                    spd: 3,
                    hp: 24,
                    crit_pct: 6,
                },
                "Radiant Ward",
            ),
            // Armor
            starter_item(
                "armor_knight",
                "Steel Brigandine",
                GearSlot::Armor,
                ItemQuality::Normal,
                0,
                GEAR_TINT_PALETTE[0].1,
                GearStats {
                    atk: 1,
                    def: 12,
                    spd: -1,
                    hp: 35,
                    crit_pct: 0,
                },
                "Plate Plating",
            ),
            starter_item(
                "armor_scout",
                "Azure Coat",
                GearSlot::Armor,
                ItemQuality::Silver,
                1,
                GEAR_TINT_PALETTE[1].1,
                GearStats {
                    atk: 4,
                    def: 8,
                    spd: 5,
                    hp: 25,
                    crit_pct: 4,
                },
                "Agile Stride",
            ),
            starter_item(
                "robe_ember",
                "Crimson Vestments",
                GearSlot::Armor,
                ItemQuality::Gold,
                2,
                GEAR_TINT_PALETTE[2].1,
                GearStats {
                    atk: 7,
                    def: 9,
                    spd: 3,
                    hp: 30,
                    crit_pct: 7,
                },
                "Ember Aura",
            ),
            // Cape
            starter_item(
                "cape_crimson",
                "Crimson Mantle",
                GearSlot::Cape,
                ItemQuality::Silver,
                0,
                GEAR_TINT_PALETTE[2].1,
                GearStats {
                    atk: 2,
                    def: 3,
                    spd: 4,
                    hp: 12,
                    crit_pct: 3,
                },
                "Swift Tailwind",
            ),
            starter_item(
                "cape_forest",
                "Forest Cloak",
                GearSlot::Cape,
                ItemQuality::Normal,
                1,
                GEAR_TINT_PALETTE[3].1,
                GearStats {
                    atk: 1,
                    def: 4,
                    spd: 5,
                    hp: 10,
                    crit_pct: 4,
                },
                "Camouflage",
            ),
            starter_item(
                "cape_royal",
                "Royal Cape",
                GearSlot::Cape,
                ItemQuality::Gold,
                2,
                GEAR_TINT_PALETTE[4].1,
                GearStats {
                    atk: 3,
                    def: 5,
                    spd: 4,
                    hp: 22,
                    crit_pct: 5,
                },
                "Commander Crest",
            ),
            // MainHand
            starter_item(
                "sword_steel",
                "Vanguard Blade",
                GearSlot::MainHand,
                ItemQuality::Normal,
                0,
                GEAR_TINT_PALETTE[0].1,
                GearStats {
                    atk: 12,
                    def: 2,
                    spd: 2,
                    hp: 0,
                    crit_pct: 6,
                },
                "Clean Edge",
            ),
            starter_item(
                "staff_azure",
                "Frostspire Staff",
                GearSlot::MainHand,
                ItemQuality::Silver,
                2,
                GEAR_TINT_PALETTE[1].1,
                GearStats {
                    atk: 15,
                    def: 1,
                    spd: 3,
                    hp: 10,
                    crit_pct: 9,
                },
                "Frostbolt",
            ),
            starter_item(
                "blade_cyber",
                "Plasma Sabre",
                GearSlot::MainHand,
                ItemQuality::Iridium,
                3,
                GEAR_TINT_PALETTE[4].1,
                GearStats {
                    atk: 20,
                    def: 2,
                    spd: 6,
                    hp: 8,
                    crit_pct: 12,
                },
                "Overcharge",
            ),
            // OffHand
            starter_item(
                "shield_oak",
                "Crest Buckler",
                GearSlot::OffHand,
                ItemQuality::Normal,
                0,
                GEAR_TINT_PALETTE[0].1,
                GearStats {
                    atk: 1,
                    def: 9,
                    spd: 0,
                    hp: 18,
                    crit_pct: 1,
                },
                "Block Stance",
            ),
            starter_item(
                "orb_emerald",
                "Verdant Orb",
                GearSlot::OffHand,
                ItemQuality::Silver,
                2,
                GEAR_TINT_PALETTE[3].1,
                GearStats {
                    atk: 6,
                    def: 4,
                    spd: 4,
                    hp: 16,
                    crit_pct: 8,
                },
                "Mana Focus",
            ),
            starter_item(
                "aegis_gold",
                "Solar Aegis",
                GearSlot::OffHand,
                ItemQuality::Gold,
                3,
                GEAR_TINT_PALETTE[4].1,
                GearStats {
                    atk: 4,
                    def: 13,
                    spd: 1,
                    hp: 28,
                    crit_pct: 4,
                },
                "Mirror Ward",
            ),
        ];
        Self {
            schema: GEAR_REGISTRY_SCHEMA.to_string(),
            items,
        }
    }

    pub fn to_agp_registry(&self) -> ItemRegistry {
        let mut reg = ItemRegistry::new();
        for def in &self.items {
            reg.register(def.item.clone());
        }
        reg
    }

    pub fn get(&self, id: &str) -> Option<&GearItemDef> {
        self.items.iter().find(|i| i.item.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut GearItemDef> {
        self.items.iter_mut().find(|i| i.item.id == id)
    }

    pub fn items_for_slot(&self, slot: GearSlot) -> Vec<&GearItemDef> {
        self.items.iter().filter(|i| i.slot == slot).collect()
    }

    pub fn upsert(&mut self, def: GearItemDef) {
        if let Some(existing) = self.get_mut(&def.item.id) {
            *existing = def;
        } else {
            self.items.push(def);
        }
    }

    pub fn generate_for_style(slot: GearSlot, prompt: &str, seed: u64) -> GearItemDef {
        let lower = prompt.to_ascii_lowercase();
        let mut rng = SplitMix64::new(seed ^ fnv1a_hash(&lower) ^ (slot as u64 + 17));

        let (style, palette_idx, quality, theme_tag) = if lower.contains("frost")
            || lower.contains("ice")
        {
            (2u8, 1usize, ItemQuality::Gold, "Frost")
        } else if lower.contains("flame") || lower.contains("fire") || lower.contains("crimson") {
            (0u8, 2usize, ItemQuality::Gold, "Flame")
        } else if lower.contains("cyber") || lower.contains("neon") || lower.contains("plasma") {
            (3u8, 1usize, ItemQuality::Iridium, "Cyber")
        } else if lower.contains("emerald") || lower.contains("forest") || lower.contains("ranger")
        {
            (1u8, 3usize, ItemQuality::Silver, "Verdant")
        } else if lower.contains("gold") || lower.contains("solar") || lower.contains("royal") {
            (2u8, 4usize, ItemQuality::Iridium, "Solar")
        } else if lower.contains("shadow") || lower.contains("dark") || lower.contains("knight") {
            (0u8, 5usize, ItemQuality::Gold, "Obsidian")
        } else {
            (
                (rng.next_usize(4)) as u8,
                rng.next_usize(GEAR_TINT_PALETTE.len()),
                ItemQuality::Silver,
                "Forged",
            )
        };

        let tint = GEAR_TINT_PALETTE[palette_idx].1;
        let base_atk = match slot {
            GearSlot::MainHand => 14 + rng.next_usize(8) as i32,
            GearSlot::OffHand => 4 + rng.next_usize(5) as i32,
            GearSlot::Head => 2 + rng.next_usize(4) as i32,
            GearSlot::Armor => 3 + rng.next_usize(4) as i32,
            GearSlot::Cape => 2 + rng.next_usize(4) as i32,
        };
        let base_def = match slot {
            GearSlot::Armor => 12 + rng.next_usize(7) as i32,
            GearSlot::OffHand => 9 + rng.next_usize(6) as i32,
            GearSlot::Head => 6 + rng.next_usize(5) as i32,
            GearSlot::Cape => 4 + rng.next_usize(4) as i32,
            GearSlot::MainHand => 2 + rng.next_usize(3) as i32,
        };
        let base_spd = 1 + rng.next_usize(6) as i32;
        let base_hp = 10 + rng.next_usize(26) as i32;
        let crit = (3 + rng.next_usize(10)) as u8;

        let trimmed = prompt.trim();
        let display_name = if trimmed.is_empty() {
            format!("{theme_tag} {}", slot.label())
        } else {
            trimmed.chars().take(28).collect::<String>()
        };
        let slug: String = display_name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let suffix = (seed % 1000).to_string();
        let id = format!(
            "gen_{}_{}_{}",
            slot.label().to_ascii_lowercase(),
            slug.trim_matches('_'),
            suffix
        );

        let affix = match palette_idx {
            1 => "+Cryo Edge",
            2 => "+Blaze Strike",
            3 => "+Wind Step",
            4 => "+Solar Guard",
            5 => "+Shadow Veil",
            _ => "+Tempered",
        };

        starter_item(
            &id,
            &display_name,
            slot,
            quality,
            style,
            tint,
            GearStats {
                atk: base_atk,
                def: base_def,
                spd: base_spd,
                hp: base_hp,
                crit_pct: crit,
            },
            affix,
        )
    }

    pub fn load_or_default(project_root: &Path) -> Self {
        let p = project_root.join(DEFAULT_ITEM_REGISTRY_REL);
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(doc) = serde_json::from_str::<Self>(&raw) {
                if !doc.items.is_empty() {
                    return doc;
                }
            }
        }
        Self::default_starter()
    }

    pub fn save(&self, project_root: &Path) -> Result<(), String> {
        let p = project_root.join(DEFAULT_ITEM_REGISTRY_REL);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create items dir: {e}"))?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(|e| format!("serialize gear: {e}"))?;
        fs::write(&p, raw).map_err(|e| format!("write registry.json: {e}"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ForgeCharacterDoc {
    pub schema: String,
    pub id: String,
    pub appearance: CharacterAppearance,
    #[serde(default)]
    pub equipped: BTreeMap<GearSlot, String>,
    pub rig: PaperDollRig,
}

impl Default for ForgeCharacterDoc {
    fn default() -> Self {
        let reg = ForgeItemRegistryDoc::default_starter();
        Self::from_seed(42, "hero", Some("Aria".to_string()), &reg)
    }
}

const RANDOM_NAMES: [&str; 12] = [
    "Aria", "Kael", "Lyra", "Dorian", "Soren", "Nyx", "Rowan", "Freya", "Cyrus", "Mira", "Talin",
    "Vesper",
];

impl ForgeCharacterDoc {
    pub fn from_seed(
        seed: u64,
        id: &str,
        name_override: Option<String>,
        registry: &ForgeItemRegistryDoc,
    ) -> Self {
        let mut rng = SplitMix64::new(seed);
        let name = name_override.unwrap_or_else(|| {
            let pick = RANDOM_NAMES[rng.next_usize(RANDOM_NAMES.len())];
            format!("{pick}-{:02}", (seed % 100))
        });
        let appearance = CharacterAppearance {
            seed,
            name,
            face_style: rng.next_usize(4) as u8,
            hair_style: rng.next_usize(5) as u8,
            skin_tone: rng.next_usize(SKIN_PALETTE.len()) as u8,
            hair_color: rng.next_usize(HAIR_PALETTE.len()) as u8,
            eye_color: rng.next_usize(EYE_PALETTE.len()) as u8,
            body_build: rng.next_usize(3) as u8,
            height_scale: 0.90 + rng.next_f32() * 0.22,
        };

        let mut equipped = BTreeMap::new();
        for slot in GearSlot::all() {
            let candidates = registry.items_for_slot(slot);
            if !candidates.is_empty() {
                let idx = rng.next_usize(candidates.len());
                equipped.insert(slot, candidates[idx].item.id.clone());
            }
        }

        let mut doc = Self {
            schema: CHAR_DOC_SCHEMA.to_string(),
            id: id.to_string(),
            appearance,
            equipped,
            rig: PaperDollRig::default(),
        };
        doc.rebuild_rig(registry);
        doc
    }

    pub fn rebuild_rig(&mut self, registry: &ForgeItemRegistryDoc) {
        let mut layers = Vec::with_capacity(7);

        let slot_layer = |slot: GearSlot| -> PaperDollLayer {
            let equipped_id = self.equipped.get(&slot);
            let item = equipped_id.and_then(|id| registry.get(id));
            PaperDollLayer {
                slot: slot.paperdoll_slot(),
                atlas: DEFAULT_PAPERDOLL_ATLAS_REL.to_string(),
                rect_offset: [0, (slot.layer_row() * PAPERDOLL_CELL_SIZE) as i32],
                tint: item.map(|i| i.tint).unwrap_or([1.0, 1.0, 1.0, 1.0]),
                z_order: slot.z_order(),
                visible: item.is_some(),
            }
        };

        layers.push(slot_layer(GearSlot::Cape));
        layers.push(PaperDollLayer {
            slot: PaperDollSlot::Body,
            atlas: DEFAULT_PAPERDOLL_ATLAS_REL.to_string(),
            rect_offset: [0, PAPERDOLL_CELL_SIZE as i32],
            tint: [1.0, 1.0, 1.0, 1.0],
            z_order: 0,
            visible: true,
        });
        layers.push(slot_layer(GearSlot::Armor));
        layers.push(PaperDollLayer {
            slot: PaperDollSlot::Hair,
            atlas: DEFAULT_PAPERDOLL_ATLAS_REL.to_string(),
            rect_offset: [0, (3 * PAPERDOLL_CELL_SIZE) as i32],
            tint: [1.0, 1.0, 1.0, 1.0],
            z_order: 40,
            visible: true,
        });
        layers.push(slot_layer(GearSlot::Head));
        layers.push(slot_layer(GearSlot::OffHand));
        layers.push(slot_layer(GearSlot::MainHand));

        self.rig = PaperDollRig { layers };
    }

    pub fn total_stats(&self, registry: &ForgeItemRegistryDoc) -> GearStats {
        let build = self.appearance.body_build % 3;
        let mut stats = GearStats {
            atk: 8 + (build as i32) * 2,
            def: 6 + (build as i32) * 3,
            spd: 12 - (build as i32) * 2,
            hp: 100 + (build as i32) * 20,
            crit_pct: 5,
        };
        for item_id in self.equipped.values() {
            if let Some(item) = registry.get(item_id) {
                stats.accumulate(&item.stats);
            }
        }
        stats
    }

    pub fn batch_generate_npcs(
        base_seed: u64,
        count: usize,
        registry: &ForgeItemRegistryDoc,
    ) -> Vec<Self> {
        (0..count)
            .map(|i| {
                let idx = i + 1;
                let npc_id = format!("npc_{idx:02}");
                let seed = base_seed.wrapping_add((idx as u64) * 7919);
                Self::from_seed(seed, &npc_id, None, registry)
            })
            .collect()
    }

    pub fn load_if_exists(project_root: &Path, rel: &str) -> Option<Self> {
        let p = project_root.join(rel);
        let raw = fs::read_to_string(&p).ok()?;
        serde_json::from_str::<Self>(&raw).ok()
    }

    pub fn load_or_default(
        project_root: &Path,
        rel: &str,
        registry: &ForgeItemRegistryDoc,
    ) -> Self {
        if let Some(mut doc) = Self::load_if_exists(project_root, rel) {
            doc.rebuild_rig(registry);
            return doc;
        }
        Self::from_seed(42, "hero", Some("Aria".to_string()), registry)
    }

    pub fn save_to(&self, project_root: &Path, rel: &str) -> Result<(), String> {
        let p = project_root.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create chars dir: {e}"))?;
        }
        let raw = serde_json::to_string_pretty(self).map_err(|e| format!("serialize char: {e}"))?;
        fs::write(&p, raw).map_err(|e| format!("write char json: {e}"))
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_rect_px(
    img: &mut RgbaImage,
    ox: u32,
    oy: u32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    c: [u8; 4],
) {
    for dy in 0..h {
        for dx in 0..w {
            let px = x0 + dx;
            let py = y0 + dy;
            if (0..PAPERDOLL_CELL_SIZE as i32).contains(&px)
                && (0..PAPERDOLL_CELL_SIZE as i32).contains(&py)
            {
                img.put_pixel(ox + px as u32, oy + py as u32, Rgba(c));
            }
        }
    }
}

fn shade(rgb: [u8; 3], factor: f32) -> [u8; 4] {
    [
        ((rgb[0] as f32) * factor).clamp(0.0, 255.0) as u8,
        ((rgb[1] as f32) * factor).clamp(0.0, 255.0) as u8,
        ((rgb[2] as f32) * factor).clamp(0.0, 255.0) as u8,
        255,
    ]
}

fn style_of(char_doc: &ForgeCharacterDoc, registry: &ForgeItemRegistryDoc, slot: GearSlot) -> u8 {
    char_doc
        .equipped
        .get(&slot)
        .and_then(|id| registry.get(id))
        .map(|d| d.visual_style % 4)
        .unwrap_or(0)
}

/// Generates the 256x448 (`4 frames x 7 layer rows` of 64x64) layered paper-doll atlas.
/// Gear rows (Cape, Armor, Head, OffHand, MainHand) use high-value grayscale luminance
/// so `PaperDollRig::compose` multiplies cleanly with each slot's `tint`.
pub fn synthesize_paperdoll_atlas(
    char_doc: &ForgeCharacterDoc,
    registry: &ForgeItemRegistryDoc,
) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(
        PAPERDOLL_CELL_SIZE * PAPERDOLL_FRAMES,
        PAPERDOLL_CELL_SIZE * PAPERDOLL_ROWS,
        Rgba([0, 0, 0, 0]),
    );
    let app = &char_doc.appearance;
    let skin = app.skin_rgba();
    let hair = app.hair_rgba();
    let eyes = app.eye_rgba();

    let w_mod: i32 = match app.body_build % 3 {
        0 => -2,
        1 => 0,
        _ => 4,
    };
    let h_off: i32 = ((1.0 - app.height_scale.clamp(0.85, 1.15)) * 12.0).round() as i32;

    let white_hi = [245, 245, 248, 255];
    let white_mid = [212, 214, 220, 255];
    let white_lo = [156, 160, 170, 255];
    let outline = [38, 42, 52, 255];

    let cape_style = style_of(char_doc, registry, GearSlot::Cape);
    let armor_style = style_of(char_doc, registry, GearSlot::Armor);
    let head_style = style_of(char_doc, registry, GearSlot::Head);
    let off_style = style_of(char_doc, registry, GearSlot::OffHand);
    let main_style = style_of(char_doc, registry, GearSlot::MainHand);

    for f in 0..PAPERDOLL_FRAMES {
        let ox = f * PAPERDOLL_CELL_SIZE;
        let bob: i32 = match f {
            1 => -2,
            3 => 1,
            _ => 0,
        };
        let stride: i32 = match f {
            1 => -3,
            3 => 3,
            _ => 0,
        };
        let base_y = h_off + bob;

        // Row 0: Cape (tinted by PaperDollLayer::tint)
        {
            let oy = 0;
            let sway = if f % 2 == 1 { -2 } else { 1 };
            let cw = 22 + w_mod + if cape_style == 2 { 4 } else { 0 };
            fill_rect_px(
                &mut img,
                ox,
                oy,
                32 - cw / 2 + sway,
                24 + base_y,
                cw,
                26,
                white_lo,
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                32 - cw / 2 + 2 + sway,
                25 + base_y,
                cw - 4,
                22,
                white_mid,
            );
            if cape_style == 2 {
                fill_rect_px(
                    &mut img,
                    ox,
                    oy,
                    32 - cw / 2 - 1,
                    22 + base_y,
                    cw + 2,
                    4,
                    white_hi,
                );
            }
        }

        // Row 1: Body / Face / Eyes / Legs
        {
            let oy = PAPERDOLL_CELL_SIZE;
            // Head
            fill_rect_px(&mut img, ox, oy, 22, 11 + base_y, 20, 16, shade(skin, 0.85));
            fill_rect_px(&mut img, ox, oy, 23, 12 + base_y, 18, 14, shade(skin, 1.0));
            // Eyes & face style
            let eye_h = if app.face_style % 4 == 3 { 2 } else { 3 };
            fill_rect_px(
                &mut img,
                ox,
                oy,
                26,
                17 + base_y,
                3,
                eye_h,
                [eyes[0], eyes[1], eyes[2], 255],
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                35,
                17 + base_y,
                3,
                eye_h,
                [eyes[0], eyes[1], eyes[2], 255],
            );
            if app.face_style % 4 == 3 {
                // Fierce brows
                fill_rect_px(&mut img, ox, oy, 25, 15 + base_y, 4, 1, shade(hair, 0.65));
                fill_rect_px(&mut img, ox, oy, 35, 15 + base_y, 4, 1, shade(hair, 0.65));
            }
            let mouth = match app.face_style % 4 {
                2 => [212, 108, 108, 255],
                _ => [138, 86, 76, 255],
            };
            fill_rect_px(&mut img, ox, oy, 29, 23 + base_y, 6, 2, mouth);

            // Torso & arms
            let tw = 18 + w_mod;
            fill_rect_px(
                &mut img,
                ox,
                oy,
                32 - tw / 2,
                27 + base_y,
                tw,
                16,
                shade(skin, 0.92),
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                32 - tw / 2 - 4,
                28 + base_y,
                4,
                12 + stride / 2,
                shade(skin, 0.88),
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                32 + tw / 2,
                28 + base_y,
                4,
                12 - stride / 2,
                shade(skin, 0.88),
            );

            // Trousers & boots
            fill_rect_px(
                &mut img,
                ox,
                oy,
                24,
                43 + base_y,
                7,
                11 + stride / 2,
                [58, 66, 92, 255],
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                33,
                43 + base_y,
                7,
                11 - stride / 2,
                [58, 66, 92, 255],
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                23,
                53 + base_y + stride / 2,
                8,
                5,
                [42, 34, 30, 255],
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                33,
                53 + base_y - stride / 2,
                8,
                5,
                [42, 34, 30, 255],
            );
        }

        // Row 2: Armor (grayscale base tinted per item)
        {
            let oy = PAPERDOLL_CELL_SIZE * 2;
            let aw = 20 + w_mod;
            fill_rect_px(
                &mut img,
                ox,
                oy,
                32 - aw / 2,
                26 + base_y,
                aw,
                18,
                white_mid,
            );
            fill_rect_px(
                &mut img,
                ox,
                oy,
                32 - aw / 2 + 2,
                28 + base_y,
                aw - 4,
                10,
                white_hi,
            );
            // Shoulder pauldrons on style 0 / 3
            if armor_style == 0 || armor_style == 3 {
                fill_rect_px(
                    &mut img,
                    ox,
                    oy,
                    32 - aw / 2 - 5,
                    25 + base_y,
                    6,
                    7,
                    white_hi,
                );
                fill_rect_px(
                    &mut img,
                    ox,
                    oy,
                    32 + aw / 2 - 1,
                    25 + base_y,
                    6,
                    7,
                    white_hi,
                );
            }
            // Belt
            fill_rect_px(&mut img, ox, oy, 32 - aw / 2, 40 + base_y, aw, 3, white_lo);
            if armor_style == 2 {
                // Flowing robe skirt
                fill_rect_px(
                    &mut img,
                    ox,
                    oy,
                    32 - aw / 2 - 1,
                    43 + base_y,
                    aw + 2,
                    8,
                    white_mid,
                );
            }
        }

        // Row 3: Hair (5 styles baked with chosen hair_color)
        {
            let oy = PAPERDOLL_CELL_SIZE * 3;
            let h_main = shade(hair, 1.0);
            let h_hi = shade(hair, 1.2);
            let h_lo = shade(hair, 0.72);
            fill_rect_px(&mut img, ox, oy, 21, 8 + base_y, 22, 6, h_main);
            fill_rect_px(&mut img, ox, oy, 23, 9 + base_y, 18, 2, h_hi);
            match app.hair_style % 5 {
                0 => {
                    // Short neat crop
                    fill_rect_px(&mut img, ox, oy, 20, 12 + base_y, 3, 6, h_lo);
                    fill_rect_px(&mut img, ox, oy, 41, 12 + base_y, 3, 6, h_lo);
                }
                1 => {
                    // Spiky
                    fill_rect_px(&mut img, ox, oy, 22, 4 + base_y, 4, 5, h_hi);
                    fill_rect_px(&mut img, ox, oy, 29, 3 + base_y, 5, 6, h_hi);
                    fill_rect_px(&mut img, ox, oy, 37, 4 + base_y, 4, 5, h_hi);
                }
                2 => {
                    // Long
                    fill_rect_px(&mut img, ox, oy, 18, 12 + base_y, 5, 22, h_lo);
                    fill_rect_px(&mut img, ox, oy, 41, 12 + base_y, 5, 22, h_lo);
                }
                3 => {
                    // Bob cut
                    fill_rect_px(&mut img, ox, oy, 19, 12 + base_y, 4, 13, h_main);
                    fill_rect_px(&mut img, ox, oy, 41, 12 + base_y, 4, 13, h_main);
                }
                _ => {
                    // Ponytail
                    fill_rect_px(
                        &mut img,
                        ox,
                        oy,
                        42,
                        11 + base_y,
                        6,
                        15 + (stride.abs()),
                        h_lo,
                    );
                    fill_rect_px(&mut img, ox, oy, 20, 11 + base_y, 3, 7, h_main);
                }
            }
        }

        // Row 4: Headgear / Helm / Hood / Crown / Visor
        {
            let oy = PAPERDOLL_CELL_SIZE * 4;
            match head_style {
                0 => {
                    // Knight Helm
                    fill_rect_px(&mut img, ox, oy, 20, 6 + base_y, 24, 9, white_mid);
                    fill_rect_px(&mut img, ox, oy, 22, 4 + base_y, 20, 4, white_hi);
                    fill_rect_px(&mut img, ox, oy, 29, 1 + base_y, 6, 5, white_hi);
                }
                1 => {
                    // Ranger Hood
                    fill_rect_px(&mut img, ox, oy, 19, 6 + base_y, 26, 9, white_mid);
                    fill_rect_px(&mut img, ox, oy, 18, 12 + base_y, 4, 12, white_lo);
                    fill_rect_px(&mut img, ox, oy, 42, 12 + base_y, 4, 12, white_lo);
                }
                2 => {
                    // Crown / Circlet
                    fill_rect_px(&mut img, ox, oy, 21, 7 + base_y, 22, 4, white_mid);
                    fill_rect_px(&mut img, ox, oy, 23, 3 + base_y, 3, 4, white_hi);
                    fill_rect_px(&mut img, ox, oy, 30, 2 + base_y, 4, 5, white_hi);
                    fill_rect_px(&mut img, ox, oy, 38, 3 + base_y, 3, 4, white_hi);
                }
                _ => {
                    // Cyber Visor
                    fill_rect_px(&mut img, ox, oy, 20, 14 + base_y, 24, 5, white_hi);
                    fill_rect_px(&mut img, ox, oy, 22, 7 + base_y, 20, 4, white_mid);
                }
            }
        }

        // Row 5: OffHand (Shield / Orb / Aegis on left side)
        {
            let oy = PAPERDOLL_CELL_SIZE * 5;
            let sy = 28 + base_y - stride / 2;
            match off_style {
                2 => {
                    // Arcane Orb
                    fill_rect_px(&mut img, ox, oy, 10, sy + 2, 10, 10, white_hi);
                    fill_rect_px(&mut img, ox, oy, 12, sy + 4, 6, 6, white_mid);
                }
                _ => {
                    // Kite / Tower Shield
                    fill_rect_px(&mut img, ox, oy, 9, sy, 12, 16, white_mid);
                    fill_rect_px(&mut img, ox, oy, 11, sy + 2, 8, 12, white_hi);
                    fill_rect_px(&mut img, ox, oy, 13, sy + 5, 4, 6, outline);
                }
            }
        }

        // Row 6: MainHand (Sword / Bow / Staff / Plasma Sabre on right side)
        {
            let oy = PAPERDOLL_CELL_SIZE * 6;
            let wy = 16 + base_y + stride / 2;
            match main_style {
                2 => {
                    // Staff
                    fill_rect_px(&mut img, ox, oy, 46, wy + 4, 3, 28, white_lo);
                    fill_rect_px(&mut img, ox, oy, 44, wy - 1, 7, 7, white_hi);
                }
                3 => {
                    // Plasma Sabre
                    fill_rect_px(&mut img, ox, oy, 46, wy + 22, 4, 7, outline);
                    fill_rect_px(&mut img, ox, oy, 46, wy - 2, 4, 24, white_hi);
                }
                _ => {
                    // Broadsword
                    fill_rect_px(&mut img, ox, oy, 47, wy, 3, 22, white_hi);
                    fill_rect_px(&mut img, ox, oy, 43, wy + 22, 11, 3, white_mid);
                    fill_rect_px(&mut img, ox, oy, 47, wy + 25, 3, 6, outline);
                }
            }
        }
    }
    img
}

/// Evaluates `PaperDollRig::compose` from `agp::render2d::anim2d` and software-blends
/// each resulting `SpriteFxCmd` layer in Z-order onto a 64x64 RGBA buffer.
pub fn composite_paperdoll_frame(
    rig: &PaperDollRig,
    atlas: &RgbaImage,
    frame_idx: usize,
    facing: FacingDir,
) -> RgbaImage {
    let mut out =
        RgbaImage::from_pixel(PAPERDOLL_CELL_SIZE, PAPERDOLL_CELL_SIZE, Rgba([0, 0, 0, 0]));
    let col = (frame_idx % (PAPERDOLL_FRAMES as usize)) as u32;
    let (_src_dir, flip_x) = facing.mirrored_source();
    let sample = AnimSample {
        state: "walk".to_string(),
        facing,
        frame_index: col as usize,
        rect: [
            col * PAPERDOLL_CELL_SIZE,
            0,
            PAPERDOLL_CELL_SIZE,
            PAPERDOLL_CELL_SIZE,
        ],
        flip_x,
        finished: false,
    };

    let mut atlas_sizes = BTreeMap::new();
    atlas_sizes.insert(
        DEFAULT_PAPERDOLL_ATLAS_REL.to_string(),
        [atlas.width(), atlas.height()],
    );

    let Ok(cmds) = rig.compose(
        &sample,
        [0.0, 0.0],
        [PAPERDOLL_CELL_SIZE as f32, PAPERDOLL_CELL_SIZE as f32],
        0.0,
        1.0,
        SpriteEffect::None,
        &atlas_sizes,
    ) else {
        return out;
    };

    let aw = atlas.width() as f32;
    let ah = atlas.height() as f32;
    for cmd in cmds {
        let [u0, v0, u1, v1] = cmd.uv;
        for py in 0..PAPERDOLL_CELL_SIZE {
            let ty = (py as f32 + 0.5) / (PAPERDOLL_CELL_SIZE as f32);
            let sy = ((v0 + ty * (v1 - v0)) * ah).floor() as i32;
            if sy < 0 || sy >= atlas.height() as i32 {
                continue;
            }
            for px in 0..PAPERDOLL_CELL_SIZE {
                let tx = (px as f32 + 0.5) / (PAPERDOLL_CELL_SIZE as f32);
                let sx = ((u0 + tx * (u1 - u0)) * aw).floor() as i32;
                if sx < 0 || sx >= atlas.width() as i32 {
                    continue;
                }
                let src = atlas.get_pixel(sx as u32, sy as u32).0;
                if src[3] == 0 {
                    continue;
                }
                let tr = ((src[0] as f32) * cmd.color[0]).clamp(0.0, 255.0);
                let tg = ((src[1] as f32) * cmd.color[1]).clamp(0.0, 255.0);
                let tb = ((src[2] as f32) * cmd.color[2]).clamp(0.0, 255.0);
                let sa = ((src[3] as f32) / 255.0) * cmd.color[3].clamp(0.0, 1.0);
                let dst = out.get_pixel(px, py).0;
                let da = (dst[3] as f32) / 255.0;
                let out_a = sa + da * (1.0 - sa);
                if out_a <= 1e-5 {
                    continue;
                }
                let inv = da * (1.0 - sa);
                let r = ((tr * sa + (dst[0] as f32) * inv) / out_a).clamp(0.0, 255.0) as u8;
                let g = ((tg * sa + (dst[1] as f32) * inv) / out_a).clamp(0.0, 255.0) as u8;
                let b = ((tb * sa + (dst[2] as f32) * inv) / out_a).clamp(0.0, 255.0) as u8;
                let a = (out_a * 255.0).clamp(0.0, 255.0) as u8;
                out.put_pixel(px, py, Rgba([r, g, b, a]));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_determinism_and_agp_item_registry_binding() {
        let reg_doc = ForgeItemRegistryDoc::default_starter();
        let agp_reg = reg_doc.to_agp_registry();
        assert!(agp_reg.get("sword_steel").is_some());
        assert!(agp_reg.get("armor_knight").is_some());

        let a = ForgeCharacterDoc::from_seed(777, "hero", Some("Kael".into()), &reg_doc);
        let b = ForgeCharacterDoc::from_seed(777, "hero", Some("Kael".into()), &reg_doc);
        assert_eq!(a.appearance, b.appearance);
        assert_eq!(a.equipped, b.equipped);

        let npcs = ForgeCharacterDoc::batch_generate_npcs(100, 4, &reg_doc);
        assert_eq!(npcs.len(), 4);
        assert_eq!(npcs[0].id, "npc_01");
        assert_eq!(npcs[3].id, "npc_04");
        assert_ne!(npcs[0].appearance.seed, npcs[1].appearance.seed);
    }

    #[test]
    fn gear_gen_paperdoll_compose_and_tint_produce_nonempty_frame() {
        let mut reg_doc = ForgeItemRegistryDoc::default_starter();
        let frost_helm =
            ForgeItemRegistryDoc::generate_for_style(GearSlot::Head, "Frost Knight Helm", 99);
        assert_eq!(frost_helm.slot, GearSlot::Head);
        let helm_id = frost_helm.item.id.clone();
        reg_doc.upsert(frost_helm);

        let mut hero = ForgeCharacterDoc::from_seed(42, "hero", Some("Aria".into()), &reg_doc);
        hero.equipped.insert(GearSlot::Head, helm_id);
        hero.rebuild_rig(&reg_doc);
        hero.rig
            .set_slot_tint(PaperDollSlot::Hat, [0.34, 0.62, 0.96, 1.0]);

        let atlas = synthesize_paperdoll_atlas(&hero, &reg_doc);
        assert_eq!(atlas.dimensions(), (256, 448));

        let south = composite_paperdoll_frame(&hero.rig, &atlas, 0, FacingDir::South);
        let west = composite_paperdoll_frame(&hero.rig, &atlas, 1, FacingDir::West);
        assert_eq!(south.dimensions(), (64, 64));
        assert!(south.pixels().any(|p| p.0[3] > 0));
        assert_ne!(south.as_raw(), west.as_raw());
    }
}
