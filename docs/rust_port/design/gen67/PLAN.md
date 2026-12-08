# Gen 6 and gen 7 (3DS) support: implementation plan

Status: **proposed, 2026-12-01; revised 2026-12-02 after an independent review** (25 findings accepted, 3 rejected
as already covered, 5 more found by the tie-break review). Nothing here is built yet. It covers X, Y, Omega Ruby, Alpha Sapphire (gen 6) and
Sun, Moon, Ultra Sun, Ultra Moon (gen 7) in the Rust router: data, engine, damage calc, recorder, replay import,
app and iOS, and how each step is tested on Super Shuckie replays.

Read with:

- `docs/rust_port/recording/gen6plus_mappers.md` (2026-09-26): the recorder-side guide. Its sections 1-3 and 6
  still hold. **Its section 4 ("the mappers today") is out of date**: see section 2 below.
- `A:\Programs\stp-unified-frontend\docs\gen6-inventory.md`: what the overlay learned about the same mappers from
  the same replays in late November.
- `docs/rust_port/recording/gen5.md` and `rust/crates/xpr-recorder/src/games/gen5.rs`: the model to copy.

## 1. Summary

The work splits into seven phases. Phases A-C need no emulator and can start now; D-F need the 3DS replay
pipeline; G is polish.

| Phase | What | Blocks | Size |
|---|---|---|---|
| A | Game data for the four pairs (`raw_pkmn_data/gen_six`, `gen_seven`), mostly from `A:\Programs\pokemon-data` plus a ROM extractor for trainers, items and places | everything | large |
| B | `Gen::Six` / `Gen::Seven` through `xpr-core`, `xpr-data`, `xpr-engine` (versions, exp formulas, EV caps, badges/stamps) | C, E | medium |
| C | Damage calc `xpr-calc/src/gen6.rs` (gen 7 shares it), ported against `stp-damage-calc/src/gen6.ts` | app battle view | medium |
| D | 3DS in the headless replay pipeline: `xpr-replay-worker` gets the Azahar core, `pab-host` rebuilt on the 3DS-aware Poke-A-Byte, `xpr-replay` picks the 3DS mappers | E, F testing | medium |
| E | Recorders `gen6.rs` and `gen7.rs` (settled-snapshot design from `gen5.rs`), with tests scripted from the replays | F | large |
| F | Verification on Scott's property replays, then on full runs | ship | medium |
| G | App, iOS, release bundle, docs; maps and move stats later | ship | small |

What already exists and is reused, not rebuilt:

- **Mappers.** All four 3DS mappers in `%APPDATA%\PokeAByte\Mappers\STANDARD\gen6|gen7` are at 0.3.0, patched by
  `stp-unified-frontend\tools\mappers\make-3ds-mappers.py`. They now serve party, moves, `team_count`, bag pockets,
  money, `battle.in_battle`, `battle.other.{battle_end,outcome,prize_money}`, `battle.opponent.{id,trainer*,team_count,party_position}`,
  per-slot battle structs, `overworld.map_index`, `game_time.*`, `meta.saves` and (gen 7) `meta.save_loaded`.
- **Emulator core.** `A:\Programs\supershuckie\supershuckie-core\src\emulator\nintendo_3ds.rs`
  (`Nintendo3DS::new_from_path`), already a dependency (`azahar-rs`) in `tools/replay_to_route/worker/Cargo.toml`.
- **Poke-A-Byte 3DS platform.** `A:\Programs\PokeAByte` HEAD `f6dd564` "Experimental 3DS support"
  (`ThreeDS_PlatformOptions` in `PokeAByteMapperXmlFactory.cs`).
- **Species, moves, learnsets, Megas.** `A:\Programs\pokemon-data\pokedex\{x_y, omega_ruby_alpha_sapphire, sun_moon,
  ultra_sun_ultra_moon, mega_evolutions}.js`, `moves\moves.js`, `moves\tm_hm.js`, `mechanics\type_chart.js`.
- **Name tables** for the mapper glossaries: `stp-unified-frontend\tools\mappers\data\refs-3ds.json` (moves,
  items 537-959, abilities).
- **Damage formulas** for gens 6-7: `A:\Programs\stp-damage-calc\src\gen6.ts`, `docs\gen6_damage_reference.md`,
  `docs\gen7_damage_reference.md`, tests in `src\__tests__\gen67.test.ts`.
- **Test replays** (Super Shuckie 2, `UserData\<rom>-data\replays\`): 14 for X (`6-X.3ds-data`), 9 for Omega Ruby,
  21 for Sun, 12 for Ultra Moon, each recording one behaviour (wild/trainer battles, double, horde, whiteout, heal,
  buy/sell, held item give/take, TM, level-up move, map changes, save-save-reset-reload, new game).
- **ROMs**: `A:\Dropbox\stp-projects\programs\roms\originals\{6-X, 6-Y, 6-Omega Ruby, 6-Alpha Sapphire, 7-Sun,
  7-Moon, 7-Ultra Sun, 7-Ultra Moon}.3ds`, decrypted (NoCrypto). Product codes read from the headers:

| Game | Product code | Router version |
|---|---|---|
| X | `CTR-P-EKJA` | `X` |
| Y | `CTR-P-EK2A` | `Y` |
| Omega Ruby | `CTR-P-ECRA` | `Omega Ruby` |
| Alpha Sapphire | `CTR-P-ECLA` | `Alpha Sapphire` |
| Sun | `CTR-P-BNDA` | `Sun` |
| Moon | `CTR-P-BNEA` | `Moon` |
| Ultra Sun | `CTR-P-A2AA` | `Ultra Sun` |
| Ultra Moon | `CTR-P-A2BA` | `Ultra Moon` |

Not found anywhere in the ecosystem: **gen 6/7 trainer data** (no `trainers/x_y.js` etc. in pokemon-data, Solodex
or Matchup Planner), **item prices and pockets**, **zone -> place names**, and **3DS map packs** (no `poke_map`
checkout on this PC; the exporter lives on the Mac). Phase A builds the first three from the ROMs; maps are out of
scope for the first release.

## 2. Where the mappers stand (re-inventory, 2026-12-01)

The September guide lists the 3DS mappers as missing almost everything the recorder needs. The 0.3.0 files now
installed cover most of it. Each "mapped" row still needs the behaviour check in phase F, because the frontend
only verified what the overlay reads.

| Guide row | Need | X/Y, OR/AS (gen 6) | S/M, US/UM (gen 7) | Status |
|---|---|---|---|---|
| A1 | game name | mapper name (`meta.gameName`, what `store.game_name()` returns): `Pokemon X and Y`, `Pokemon Omega Ruby and Alpha Sapphire` | `Pokemon Sun and Moon`, `Pokemon Ultra Sun and Ultra Moon` | mapped (the unprefixed `meta.game_name` property is the overlay's) |
| A2/A3 | save loaded / reset | `player.name` empties on reset (frontend, all four replays); `player.team_count` | same + `meta.save_loaded` | mapped, check |
| A4 | save signal | `meta.saves` u32 at literal `0x08C82A98` (XY), `0x08C87284` (ORAS) | `0x3313D63C` (SM), `{save_block}+0x69774` (USUM) | mapped, **unverified that it is a save counter** |
| B1 | area | `overworld.map_index` (zone id); `map_name` exists | same; USUM sits at 0 for ~2 s around doors/battles | mapped; names need a recorder table |
| C1 | party | `player.team.N.*` incl. `moves.M.move`, `internals.personality_value`, `stats.hp(_max)`, `held_item`, `friendship`, `ivs/evs` | same | mapped |
| C3 | garbage read | none (JS decrypts each frame) | none | rely on validation + checksum + settle |
| E1 | bag | `bag.items`, `key_items`, `tm_hm`, `medicine`, `berries` (210/250 slots) | `bag.items`, `medicine`, `tmhm`, `berries`, `key_items`, `z_crystals` (+ USUM `battle_items`) | mapped; **gen 6 pockets too small** (item 4) |
| E2 | money | `bag.money` | `bag.money` | mapped |
| G1/G2 | battle on / decided | `battle.in_battle`, `battle.other.battle_end` (257 then 1 on a win), `battle.other.outcome` | `battle.in_battle` (object pointer `0x3417F98C`), `battle_end` (+0xA50), `outcome` (+0xA7C: 7 undecided, 1 won, 0 lost) | mapped |
| G3/G4 | trainer id | `battle.opponent.id` (+0x958), 0 = wild | `+0xB00` (SM), `+0xB04` (USUM); `opponent_2.id` | mapped; **gen 6 has no `opponent_2`** |
| G5 | double / horde / SOS | no battle format property | none | **missing**: infer (below) |
| G6-G8 | enemy count, on-field slot, per-slot HP | `battle.opponent.team_count`, `.party_position`, `battle.opponent_team.N.*`, `battle.player_team.N.*` | same (gen 7 structs hold leftovers outside battle) | mapped |
| G10 | prize money | `battle.other.prize_money` | same | mapped (a free cross-check) |
| F3 | enemy held item | `battle.opponent_team.N.held_item` | same | mapped, check it nulls on Thief |
| H1 | clock | `game_time.*` | `game_time.*` (SM's old address was said to be wrong; frontend uses it) | not needed by the snapshot design |
| move stats | `battle.move_tracking.*` | none | none | out of scope (route `move_stats` stays empty) |
| - | badges, trainer strings, state | `player.badges.0-7`; `battle.opponent.trainer_name` / `trainer_class_name`; `meta.state` (Battle/Overworld) | trainer strings, `meta.state` | mapped; the trainer strings give a free check of `trainers.json` names against `rom_id` |

Mapper work left (in `make-3ds-mappers.py`, so a Poke-A-Byte mapper update can be re-patched the same way):

1. Confirm `meta.saves` changes on every save and nothing else (replays `*save, save, reset, reload*`). If not,
   find the counter as gen 5 did (dump the save image around two saves with nothing changed, diff).
2. Gen 6 `battle.opponent_2.id` for the multi battles with two opponents (X/Y has several), at the battle
   object next to `+0x958`.
3. A battle-format value (single / double / triple / rotation / horde / SOS / multi) if one is found at the battle
   object. Until then the recorder infers it (enemy count on field, trainer data `battle_type`).
4. Whole pockets. Gen 6 is the gap: XY declares items 50 / key 30 / TM-HM 50 / medicine 40 / berries 40 slots and
   ORAS 80/40/50/40/40, against PKHeX's gen 6 pouches of 400 / 96 / 108 / 64 / 72 (XY has 105 TMs and HMs). Extend
   them in `make-3ds-mappers.py`. Gen 7 already matches PKHeX: SM 430/64/108/72/184/30, USUM 427/60/108/67/198/35
   + 11 battle items. Undeclared slots are invisible to the recorder's diff.

Record the decisions in `docs/rust_port/recording/gen6.md` / `gen7.md` (new, the shape of `gen5.md`).

## 3. Phase A: game data

Target layout, the same as gen 5 (`raw_pkmn_data/gen_five`):

```
raw_pkmn_data/gen_six/
  items.json  moves.json  type_info.json  fights_info.json
  x_y/pokemon.json            x_y/trainers.json
  omega_ruby_alpha_sapphire/pokemon.json   .../trainers.json
raw_pkmn_data/gen_seven/
  items.json  moves.json  type_info.json  fights_info.json
  sun_moon/pokemon.json       sun_moon/trainers.json
  ultra_sun_ultra_moon/pokemon.json        .../trainers.json
```

Formats are exactly gen 5's (see `raw_pkmn_data/gen_five/black_white/*.json`): `pokemon.json` keyed by species
with `rom_id`, `national_dex_number`, `base_stats`, `ev_yield`, `type_1/2`, `base_experience`, `growth_rate`,
`abilities`, `hidden_ability`, `level_up_learnset` (`[level, move]`), `tm_hm_learnset`, evolutions; `trainers.json`
`{"trainers": [{rom_id, is_double_battle, trainer_class, trainer_name, battle_type, items, pokemon[], trainer_location,
ai_flags, money}]}`; `moves.json` keyed by name; `items.json` `{"items": [...]}` of `{rom_id, purchase_price, key_item,
pocket, name}`.

### New files

| File | What it does |
|---|---|
| `tools/data/gen67/build_from_pokemon_data.mjs` | Node script (pokemon-data is ES modules; the frontend's `tools/gen6/build-data.mjs` is the precedent). Writes each pair's `pokemon.json` from `pokedex/<pair>.js`, both gens' `moves.json` from `moves/moves.js` (`moves['6']`, `moves['7']`) and `move_effects.js`, `type_info.json` from `mechanics/type_chart.js` (adds Fairy and the gen 6 Steel changes) plus gen 5's `held_item_boosts` extended with the Pixie Plate and gen 6/7 items. Names go through the same spelling the router already uses (gen 5 aliases in `loaders.rs` `gen5_species_alias`). Forms (Megas, Alolan forms, Rotom, Oricorio, Lycanroc ...) become their own entries the way gen 5 handles `Shaymin (Sky)`. |
| `tools/data/gen67/extract_rom.py` | Reads the decrypted `.3ds` romfs (NCSD -> NCCH -> romfs -> GARC; `pyctr` reads NoCrypto images; installing it needs Scott's OK). Dumps: trainer data + trainer Pokemon (trdata/trpoke GARCs: XY `a/0/3/8` + `a/0/4/0`, ORAS `a/0/3/6` + `a/0/3/8`, SM/USUM `a/1/0/5` + `a/1/0/6`, per pkNX; confirm the numbers on the first run), trainer class names and prize money per class, trainer names (game text), item data (buy price, pocket), zone -> location-name tables. Writes intermediate JSON under `tools/data/gen67/out/`. |
| `tools/data/gen67/build_trainers.py` | Turns the dump into `trainers.json`: `rom_id` = the trdata index (the value `battle.opponent.id` reads: SM Youngster Jimmy = 25, Audrey 459 per the mapper comment), names in the `Class Name (id)` style gen 5 uses for duplicates, `money` = the class's base payout as the recorder's prize check expects (gen 5 stores base/4 of the byte; measure the gen 6/7 convention from `battle.other.prize_money` on the first trainer replay), `battle_type` (Singles, Doubles, Triples, Rotation, Multi), `is_double_battle`, held items, moves (trpoke flags say whether moves are set or level-up defaults; fill defaults from the learnset like gen 4/5 do), `experience_yield` from base exp. The gen 4/5 loader requires per-mon `stats`, `ivs`, `nature` and `ability` (`loaders.rs:532-575`), so compute them. Gen 6: IVs from the difficulty byte, nature from the gen 4/5-style PID. Gen 7: trpoke stores IVs, EVs and nature, so add an optional `evs` field and include EVs in `stats`. Write `forme` and `trainer_gender` as gen 5 does. `trainer_location` has no ROM source (it is not in trdata): write `null` in the first release, with area weather and location filters off for 3DS. |
| `tools/data/gen67/build_items.py` | `items.json` from the item data dump + English names (`refs-3ds.json`), with `pocket`, `key_item`, `purchase_price`; TM entries named `TMxx Move` like gen 5. Gen 6/7 item ids 1-638 should equal gen 5's; cross-check names against `gen_five/items.json`. |
| `tools/data/gen67/README.md` | How to re-run, which ROM each output came from, the checks below. |
| `raw_pkmn_data/gen_six/fights_info.json`, `gen_seven/fights_info.json` | Hand-written: `badge_rewards` (gen 6: 8 Kalos / 8 Hoenn badges; gen 7: island kahunas map to the four stamps, see phase B), `major_fights` (rivals, gym leaders / trial captains + kahunas, Elite Four, Champion, Team Flare/Magma/Aqua/Skull/Aether bosses), `fight_rewards` (the TM each leader hands over), `trainer_timing_info`. Scott's call on which fights are "major". |
| `rust/crates/xpr-recorder/src/games/gen6_places.rs`, `gen7_places.rs` | Zone id -> place name tables generated from the zone dump, the same shape as `gen5_places.rs`, so sub-maps of one town share a folder name. |

Contribute the trainers back to `A:\Programs\pokemon-data\trainers\{x_y, omega_ruby_alpha_sapphire, sun_moon,
ultra_sun_ultra_moon}.js` (through a `data_objects` generator like `generate_heartgold_soulsilver_trainers.py`), so
Solodex, Matchup Planner and the overlay get them too. Scott decides whether that happens now or later.

### Checks

- `cargo test -p xpr-data`: new `tests/gen67_data.rs` loads all eight versions, checks every trainer's species,
  moves, items and abilities resolve, every learnset move exists in `moves.json`, and spot values (X: Viola's
  Surskit and Vivillon; Sun: Hau's first battle; Kahuna Hala in SM).
- Trainer ids against the mapper: the first trainer of each pair's `*trainer battles*` replay must read the
  `rom_id` `trainers.json` gives that trainer (phase F has the command).

## 4. Phase B: `Gen::Six` and `Gen::Seven` in the core crates

Every `match` on `Gen` has to gain two arms; the compiler finds them. Sites the compiler will not flag (an `if`,
`matches!`, `== 5` or a `_` arm), each to extend by hand:

- `gen_data.rs:270` `if self.gen != Gen::Five`, and the Elite Four match at 339-362
- `loaders.rs:534, 542` (gen 5 name aliases) and `:676, :686` (`matches!(Three | Four | Five)` duplicate-name checks)
- `gen_consts.rs:767` (custom-move-data tables) and `:972` (PP lock)
- `starter.rs:329-331` (`form_species_name(.., generation == 5)`)
- `pp_ledger.rs:275`, `state.rs:789`

The ones with real decisions:

| File | Change |
|---|---|
| `xpr-core/src/consts.rs` | `X_VERSION = "X"`, `Y_VERSION`, `OMEGA_RUBY_VERSION`, `ALPHA_SAPPHIRE_VERSION`, `SUN_VERSION`, `MOON_VERSION`, `ULTRA_SUN_VERSION`, `ULTRA_MOON_VERSION`; extend `VERSION_LIST` and `VERSION_COLORS` (20 -> 28); `TYPE_FAIRY`. |
| `xpr-data/src/model.rs` | `Gen::Six`, `Gen::Seven` in the enum, `number()`, `from_number()`, and the two EV branches (lines ~345, ~387). Add `single_stat_ev_cap(gen) -> i64` (255 for gens 3-5, 252 for 6+). Use it in `actual_addable_evs` (model.rs:517, which gains a `gen` argument) and at its other users: `xpr-app/src/dialogs.rs:1827`, `editors.rs:1588`, `xpr-mobile/src/session/drafts.rs:328`, `options.rs:243`. |
| `xpr-data/src/registry.rs` | `builtin_sources`: X/Y -> `(Gen::Six, "gen_six", "x_y", ...)`, OR/AS -> `omega_ruby_alpha_sapphire`, S/M -> `(Gen::Seven, "gen_seven", "sun_moon", ...)`, US/UM -> `ultra_sun_ultra_moon`. |
| `xpr-data/src/exp.rs` | `calc_xp_yield_gen6(base, level, is_trainer, lucky_egg, past_evo, affection, share)`: the flat gen 1-4 formula with gen 6's multipliers (trainer 1.5, Lucky Egg 1.5, 1.2 at or past the evolution level, 1.2 with affection; Exp. Share half to non-participants). `calc_xp_yield_gen7(base, level, player_level, lucky_egg, past_evo, affection, share)`: `(b*L/5 * 1/s * ((2L+10)/(L+Lp+10))^2.5 + 1)` times Lucky Egg 1.5, past evolution 1.2 and affection 1.2. **No trainer 1.5x in gen 7** (confirm on Sun `trainer battles, wild battles, running`). It is a new function, not `calc_xp_yield_gen5`, whose `fx_sqrt` copies DS fixed point; fit the 3DS rounding from at least 6 level pairs read off the replays. **Gens 6 and 7 never divide exp among participants**: each participant gets the full amount (`s = 1`); with Exp. Share on a non-participant gets half (`s = 2`); in gen 6 with Exp. Share off a non-participant gets nothing. Route `exp_split` for gens 6/7: 1 when the solo mon took part, 2 when it did not and Exp. Share is on, no exp event when it did not and Exp. Share is off. `snapshot.rs`'s exp-split solving is gen 5 logic; gens 6/7 must not use it. Confirm on X `trainer battles - switching pokemon` and Sun `switching battlers`. Unit tests with values read from the replays. |
| `xpr-engine/src/state.rs` (`defeat_pkmn`, ~line 789) | `if gen == 5` becomes a match: 5 -> `calc_xp_yield_gen5`, 6 -> `calc_xp_yield_gen6`, 7 -> `calc_xp_yield_gen7`. The "past evolution level" flag comes from the species' evolution data at `cur_level`. Affection: a route-level option (`affection_bonus: bool`, default off) on the solo mon, since memory cannot be assumed; the recorder warns when paid exp matches only with it. |
| `xpr-data/src/stats.rs` | `vitamin_consts`: gen 6/7 like 3-5 (10 per use, up to 100). Stat formula unchanged. Gen 6+ EV cap 252. `blackout_base_val` holds for 6/7 (check on the whiteout replays). |
| `xpr-data/src/badges.rs` | `GEN6_XY_SLOTS` (bug, cliff, rumble, plant, voltage, fairy, psychic, iceberg), `GEN6_ORAS_SLOTS` (gen 3's eight), `GEN7_SLOTS` = the four island stamps (melemele, akala, ulaula, poni) awarded by each kahuna's `badge_rewards` entry. No badge stat boosts in 6/7 (same `false` arms as 4/5). Because ORAS and XY differ, `slots()` keys on version, not only `Gen`. |
| `xpr-data/src/gen_data.rs` | Field moves (HMs exist in 6, none in 7: Poke Ride), `max_pp`, gym-leader listing (gen 7: trial captains + kahunas from `fights_info`), `is_major_fight`. |
| `xpr-data/src/gen_consts.rs` | Natural Gift table (gen 6 powers changed), Metronome uncallable list for 6/7, always-crit moves (gen 5's list carries over), PP item effects. |
| `xpr-data/src/loaders.rs` | The ten `Gen::Four | Gen::Five` branches extend to Six/Seven (trainer party reading, held items, `rom_id`, location). Form names for gen 6/7. |
| `xpr-data/src/area_weather.rs` | Gen 6/7 weather areas (Route 8 rain in X/Y, Route 120 etc. in OR/AS; Sun/Moon has few). Optional for the first release. |
| `xpr-data/src/gen_data.rs` `get_hidden_power` (478), `stats.rs` `hidden_power_powers` (992), `xpr-app/src/custom_dvs.rs` power picker (288) | Gens 6/7: Hidden Power is always 60 (the type still follows the IVs). The picker shows the type only. |
| `xpr-data/src/gen_data.rs` `get_stat_xp_yield` (612) | Gen 6 like gens 4-5 (Power items +4, Macho Brace x2). Gen 7: Power items +8. Extend `tests/stat_exp_yield.rs`. |
| `xpr-engine/src/state.rs` `learn_move` (526-548) | Do not consume a TM when `gen >= 5`; HMs and key items are unchanged. This also fixes gen 5, which consumes TMs today. Run the gen 5 tests and corpus after the change. Do not mark TMs `key_item`: that blocks selling them (state.rs:130). |
| `xpr-data/src/send_out_order.rs` | Gen 6/7 AI send-out order (the overlay's `docs/send-out-order.md` has no 3DS rules yet). First release: fall back to party order and let the recorder's ROAR-style correction fix it. |

Model gaps to note, not to solve in the first release (they show as recording warnings, not bugs): Mega Evolution
mid-battle (stat change for the damage view), Z-moves, the gen 7 totem stat boosts, O-Powers / Roto Loto
multipliers on exp and prize money, Happy Hour prize doubling, Pokemon-Amie/Refresh affection, gen 7 SOS allies'
doubled EV yield.

Tests: `xpr-data/tests/gen67_exp.rs` (formula values from the replays), extend `metronome.rs`,
`xpr-engine` route round-trip for a gen 6 and gen 7 route.

## 5. Phase C: damage calc

| File | Change |
|---|---|
| `xpr-calc/src/gen6.rs` (new) | Port of `stp-damage-calc/src/gen6.ts` onto the router's `DamageArgs`/`DamageRange` (the API `gen5.rs` implements): crit 1.5x, crit stages 1/16, 1/8, 1/2, 1 (gen 6) and 1/24, 1/8, 1/2, 1 (gen 7), Fairy, the gen 6 type chart, gems only Normal Gem, -ate abilities 1.3x (1.2x gen 7), Parental Bond, Aurora Veil and Z-move power for gen 7 behind `gen == Seven`. |
| `xpr-calc/src/lib.rs` | The four dispatch matches (`calculate_damage`, `hit_model`, `get_crit_rate`, `get_move_accuracy`) route Six and Seven to `gen6`. |
| `docs/rust_port/golden/damage_cases_gen67.json` + `tools/data/gen67/damage_cases.mjs` + `xpr-calc/tests/damage_cases_gen67.rs` | Generate gen 6/7 cases by running `stp-damage-calc` (the reference Scott's other apps use), in the `{cases: [...]}` shape `damage_cases.rs` reads, and replay them in a new test. Leave `damage_cases.json` alone: it was recorded from the deprecated Python tests and its recorder is gone. |

## 6. Phase D: 3DS in the replay pipeline

The router's `replay_to_route` and the app's "Import replay" button play Super Shuckie replays through
`xpr-replay-worker` + `pab-host`. Neither knows the 3DS yet (`memlog.cjs` notes "the Router's has no 3DS core yet";
the overlay used separate builds).

| File | Change |
|---|---|
| `tools/replay_to_route/worker/src/main.rs` | `make_core`: a `ReplayConsoleType::Nintendo3DS` arm calling `Nintendo3DS::new_from_path(rom_path, &[], user_dir, clock, &Nintendo3DSSettings::default())`. The 3DS core reads the ROM file itself, but the replay player still needs the ROM's bytes: every 3DS replay on disk is format v9/v10 (`wants_rom()`), whose delta keyframes copy bytes from the ROM. Memory-map the ROM (`memmap2`, as the replay already is) and pass the map to `player.set_rom`; never `fs::read` or clone a 2-4 GB file. `find_rom`: add `3ds`, `cci`, `cxi`; replays name the ROM `Pokemon X.3ds` while the files are `6-X.3ds`, so also match without `Pokemon ` and without the `N-` prefix; hash with streaming blake3 over the map and cache it by path, size and mtime. `console_name`: a `Nintendo3DS => "3DS"` arm. `XPR_3DS_USER_DIR` is new code (nothing reads it today). `user_dir`: a fresh copy of `supershuckie 2\UserData\azahar` (nand, sdmc, sysdata, config; not the shader cache) under a short path, the worker's working folder its parent, as `gen6-inventory.md` "Logging a 3DS replay headlessly" describes; one copy per worker process, copied again per run. `Nintendo3DSSettings::default()` and `&[]` for `rom` are right (`supershuckie-core/examples/replay_rehydrate.rs:54`). The 3DS core has no save memory (`save_sram` is empty), so answer `sram` false for 3DS and log it: only `meta.saves` shows saves between keyframes. **Start from the prototype** the overlay work left in a temp folder, now copied to `docs/rust_port/design/gen67/worker3ds_prototype_main.rs` (the `Nintendo3DS` arm, `XPR_3DS_USER_DIR`, `console_name`); replace its no-ROM mode (which never loads a keyframe) with the mmap. Add `goto/read/write` test commands if the overlay's `starter-write-test` should share this worker. |
| `tools/replay_to_route/worker/Cargo.toml` | Already lists `azahar-rs` with `link-cores`; make sure the Azahar static libs are in `SUPERSHUCKIE_BUILD_DIR` (`A:\Programs\supershuckie\build`, built on the `3ds` branch). |
| `tools/replay_to_route/build.sh` + `README.md` | Build the worker with the 3DS core; rebuild `pab-host` from `A:\Programs\PokeAByte` at `f6dd564` or later on branch `3DS_Support` (build.sh archives `HEAD`, so keep that branch checked out; the current vendored build is `9cc1e7f`, before 3DS support); document the azahar folder copy. |
| `tools/replay_to_route/bundle.py` | `MAPPER_DIRS` (line 40) adds `STANDARD/gen6`, `STANDARD/gen7`; the copied licences add Azahar's (GPL-2.0-or-later) from the Super Shuckie checkout. |
| `xpr-replay/src/procs.rs`, `pipeline.rs`, `xpr-app/src/bin/replay_to_route.rs` | `WorkerProc::start` (called per slot at `pipeline.rs:233, 706`) gets a working folder and `XPR_3DS_USER_DIR` per process: its own azahar copy, found from the replay path (`<rom>.3ds-data\..\azahar`) or `--azahar-dir`. For 3DS, cap the slots by RAM (~0.6 GB per worker plus a GL context; the mmapped ROM is shared). **Unverified risk:** a chunk that starts at a keyframe between an in-replay save and a later reset/Continue loads whatever save is in its folder copy. Run save/reset replays as one chunk (`--slots 1`; memlog `--chunks 1`) until a chunked run is shown to give the same route. |
| `rust/crates/xpr-replay/src/game.rs` | `rom_code` learns the 3DS header (NCSD magic at 0x100; NCCH at `u32@0x120 * 0x200`; product code at NCCH + 0x150). `choose` maps the eight codes in section 1 to `STANDARD/gen6/pokemon_x_y.xml`, `.../pokemon_omega_ruby_alpha_sapphire.xml`, `STANDARD/gen7/pokemon_sun_moon.xml`, `.../pokemon_ultra_sun_moon.xml` and the version. `rom_code` tests `rom[0x100..0x104] == b"NCSD"` before the GBA (0xB2) and GB tests, because in an NCSD image 0xB2 is inside the RSA signature. The product code is at `0x4150..0x4160`, so callers pass the first 32 KB (`replay_import.rs:126` now reads the whole file). Unit test: a synthetic NCSD header with `0x96` at 0xB2 still picks the 3DS mapper. |
| `rust/crates/xpr-app/src/replay_import.rs`, `replay_bundle.rs` | Read only the ROM header; pass the azahar user-dir copy to the worker; progress estimate for 3DS (Azahar runs about 365-430 fps headless per the spike report, a keyframe load ~0.5 s, so chunks are fewer and longer). |
| `rust/release_assets.py`, `rust/replay_tools.json` | The replay-tools bundle grows by the Azahar core (the spike's static exe was 66 MB). Rebuild and re-hash. |
| `tools/replay_to_route/run_corpus.py` | Add one known-good 3DS replay per pair once full runs exist. |

Check for this phase: the new worker serves one job over a copy of `xy-properties-badge1.replay`, and the first
snapshot through `pab-host` reads `player.team.0.species` = the lead (`--info` alone does not touch the core);
`memlog.cjs --worker <new worker> --pab <new pab-host>` over the same replay gives the same log the overlay team
recorded on 2026-11-26.

## 7. Phase E: the recorders

Use the gen 5 design (settled snapshots, every decision in `on_idle`), as the September guide recommends. Gen 6 and
gen 7 get one file each because their battle signals and save handling differ, sharing everything else through a
module both use.

| File | Contents |
|---|---|
| `xpr-recorder/src/games/snapshot.rs` (new, extracted from `gen5.rs`) | The parts of `gen5.rs` that are not gen 5 specific: `Snap` (party + bag + money), validation, the settle timer, the diff -> events rules (purchase, sale, vitamin, candy, evolution, TM/tutor/deleter, held items, Premier Ball bonus, key-item duplicates, battle reward), `settle_reset`, solo-mon tracking by personality value, exp-split solving. `gen5.rs` keeps its gen 5 keys and battle word and calls into it. **Do this as a pure refactor first with `cargo test -p xpr-recorder` green** (the gen 5 FSM tests are the safety net), then add the 3DS machines. |
| `xpr-recorder/src/games/gen6.rs` (new) | `Gen6Keys` (paths from section 2), `Gen6Machine::new(controller, info, Flavor::XY / ORAS)`. Battle: on = `battle.in_battle`; decided = `battle.other.battle_end != 0` or `outcome` decided; trainer = `battle.opponent.id != 0` (allow a few frames after `in_battle`, as gen 5); enemy faints from `battle.opponent_team.N.hp` > 0 -> 0 (records keep order when one faints); participants from `battle.player.party_position` and `battle.player_active.exp_participated` (+15; it exists only on `player_active`/`opponent_active`, not `battle.player_team.N`), with the gen 6/7 no-division rule from section 4; horde = five enemy records on field at once in a wild battle (wild events with quantity); double from trainer data or two enemy records active. Prize check against `battle.other.prize_money`. Save = `meta.saves` delta; reset = `player.name` empty / `team_count` 0. Area = `gen6_places::place(map_index)`. |
| `xpr-recorder/src/games/gen7.rs` (new) | Same, plus: battle teams hold leftovers outside battle (read only while `in_battle`), `opponent_2.id`, SOS battles (the enemy record count grows mid-battle; each called ally is a wild event), totem battles (wild, boosted), `meta.save_loaded` for new game / reset, US/UM `map_index` dropping to 0 for ~2 s (keep the area while 0), Z-crystal pocket (key-item-like, no events), no HMs. `player.trainer_flags` bit array (Sun/Moon mapper only; US/UM has none) as a cross-check that a trainer was beaten. |
| `xpr-recorder/src/games/gen6_places.rs`, `gen7_places.rs` | From phase A. |
| `xpr-recorder/src/games/mod.rs` | `create_recorder` arms 6 and 7: `["Pokemon X and Y"]`, `["Pokemon Omega Ruby and Alpha Sapphire"]`, `["Pokemon Sun and Moon"]`, `["Pokemon Ultra Sun and Ultra Moon"]`. These are the mapper `name` attributes, which `store.game_name()` (meta `gameName`) returns; the unprefixed strings are the `meta.game_name` property, which only the overlay reads. "Pokemon Sun and Moon" is not a substring of the US/UM name; still add a test that a Sun route refuses the US/UM mapper and the reverse. |
| `xpr-recorder/src/starter.rs` | `detect_version`: check `ultrasun` / `ultramoon` before `sun` / `moon`, `omegaruby` / `alphasapphire` before `ruby` / `sapphire`, `x and y` as a whole name (a bare `has("x")` would match anything). `detect_sibling` pairs X->Y, Omega Ruby->Alpha Sapphire, Sun->Moon, Ultra Sun->Ultra Moon. Quick start reads `player.team.0.{species, level, ivs.*, nature, ability}` (names in these mappers). Add the four full mapper names to the `cases` list. |
| `xpr-recorder/src/games/common.rs` | `Gen45Converter` spelling fixes for gen 6/7 names (Flabebe accents, Type: Null, Jangmo-o, Mr. Mime, Farfetch'd, Tapu names, form suffixes) so mapper glossary strings meet `pokemon.json`/`items.json`/`moves.json` names. |
| `xpr-recorder/tests/gen6_fsm.rs`, `gen7_fsm.rs` (new) | Like `gen5_fsm.rs`: a `FakeHost` and a scripted `PropertyStore`. The scripts come from real memory logs (`memlog.cjs` + the frontend's `mem-to-scenario.ts`) of the property replays, one test per replay behaviour, with the frame numbers in comments. |
| `docs/rust_port/recording/scenarios/` | A quick-start scenario per pair for `run_quickstart.py`. |

Behaviour table to fill before writing the machines (the guide's section 6 questions, answered per pair from the
replays in phase F step 1): battle start order, when the party gets its post-battle update vs `battle_end`,
whether exp lands mid-battle, trainer id timing, horde/double/SOS numbering, garbage reads (summary screen, move
reorder, held item give), level-up prompt lag after Rare Candy / evolution, save counter behaviour, reset and
reload timing, area id behaviour, heal behaviour (Pokemon Center vs free heals), pocket sizes, prize money vs
`trainers.json`.

## 8. Phase F: testing with Super Shuckie

All headless first, on copies of the replays, at about a third of the CPU (`--cpus 8`, `cargo -j 8`, memlog
`--chunks 8`; `--chunks 1` for replays that save, reset or load). One warned live session at the end, never a launch loop.

### Step 1: memory logs of every property replay

For each replay listed in section 1 (copy it to a scratch folder first; playing one in the app writes bookmarks):

```
node A:\Programs\stp-unified-frontend\tools\markers\memlog.cjs --replay <copy> ^
     --rom "A:\Dropbox\stp-projects\programs\roms\originals\6-X.3ds" ^
     --mapper STANDARD/gen6/pokemon_x_y.xml ^
     --worker A:\pkmn_yellow_xp_router\tools\replay_to_route\out\xpr-replay-worker.exe ^
     --pab A:\pkmn_yellow_xp_router\tools\replay_to_route\out\pab-host\pab-host.exe ^
     --paths "^(meta\.|player\.|bag\.|battle\.|overworld\.|game_time\.)" ^
     --snapshot <out>\x-badge1.snap --out <out>\x-badge1.mem.csv
```

Each log answers rows of the behaviour table; write the answers into `gen6.md` / `gen7.md` with the replay name and
frame. Replays that reset or load a save need the azahar folder copy (phase D).

| Behaviour | X replay | OR replay | Sun replay | Ultra Moon replay |
|---|---|---|---|---|
| Wild win / catch / run | `wild battles - win, catching, running` | `wild, trainer, wild` | `trainer battles, wild battles, running`, `catching a pokemon` | `catching a wild pokemon` |
| Trainer battle, switching | `trainer battles - switching pokemon` | `battle, mart trip` | `switching battlers` | `battle, save, battle` |
| Double / horde | `double battle`, `horde battle` | - | - | - |
| Whiteout | `whiteout` | - | `lost a battle (whiteout)` | `item flags, trainer flags, whiteout` |
| Heal | `heal, heal, buy, buy, sell, buy` | - | `pokecenter heal`, `... already fully healed` | `pokecenter heal (2)` |
| Buy / sell | same | `battle, mart trip` | `mart - purchases`, `mart - sold ...` | `mart buy, mart sell` |
| Held item | `held item - give, take` | - | `held item - giving`, `- taking` | `held item - give`, `- take` |
| TM / level-up move | - | - | `picking up a tm`, `teaching tm (work up)`, `teaching a new level up move` | `teach tm move`, `learn level up move` |
| Area | `map index changes` | `map index changes` | `area changes`, `map changes` | - |
| Save / reset | `save, save, reset, reload` | same | same, `saving` | same |
| New game | `new game` | - | `default-0` | - |
| Badge | `badge1`, `badge2` | `badge2` | - | - |
| Garbage reads | - | - | `in battle - opening the summary screen` | - |

Not yet used: Omega Ruby `default-0` (88 MB), `default-0-resume` (487 MB) and `default-0-resume-resume` (517 MB);
Ultra Moon `default-0` (24 MB); Sun `trainer flags, item flags`; the options-change replays of all four games. Check
the first frames of each `default-0`: they may already be the OR/AS and US/UM new games listed as gaps below.

Gaps to ask Scott to record (short replays, same naming): an OR/AS and US/UM new game, a gen 6 Rare Candy +
vitamin + evolution, a gen 7 SOS battle and a totem, a gen 7 Rare Candy + evolution, an ORAS double battle, a TM
in gen 6.

### Step 2: recorder unit tests from the logs

Turn each log into a `gen6_fsm.rs` / `gen7_fsm.rs` case (`mem-to-scenario.ts --initial <snap>` gives the
starting store). `cargo test -p xpr-recorder`.

### Step 3: replay to route on the property replays

```
cd A:\pkmn_yellow_xp_router\rust
cargo build --release --bin replay_to_route -j 8
target\release\replay_to_route.exe <copy of xy-properties-badge1.replay> --accept-current ^
    --out C:\tmp\g6\x-badge1.json --log-dir C:\tmp\g6\x-badge1-logs --cpus 8
py -3.14 ..\tools\replay_to_route\route_summary.py C:\tmp\g6\x-badge1.json
cargo run -p xpr-engine --example route_errors -- C:\tmp\g6\x-badge1.json
py -3.14 ..\tools\replay_to_route\exp_drift.py C:\tmp\g6\x-badge1.json C:\tmp\g6\x-badge1-logs
```

Pass criteria per replay: the events match what the replay shows (checked against screenshots where unclear),
no `ERROR RECORDING!` notes, the end-of-run level/exp/moves check passes, `exp_drift.py` shows zero drift.
`XPR_REPLAY_TRACE` and `--dense-all` for anything that does not.

### Step 4: full runs

Once Scott records real solo runs on the 3DS games (at least to the second badge / second trial per pair), run
`replay_to_route` over the whole run, add one per pair to `run_corpus.py`, and keep it in the corpus check.

### Step 5: one live check

With Scott's go-ahead and a warning first: Super Shuckie 2 + Poke-A-Byte (3DS build) + the router's "Start
Recording" quick start on one 3DS game for a few minutes (a wild fight, a trainer fight, a save). Compare the live
route with `replay_to_route` of the replay of that session. A difference points at live timing; the same bug in both
points at the recorder or mapper.

## 9. Phase G: app, iOS, docs

| File | Change |
|---|---|
| `xpr-app/src/pages.rs` | `game_info`: X/Y and OR/AS -> `("Generation 6", "3DS", "In Alpha")`, the four gen 7 -> `("Generation 7", "3DS", "In Alpha")`; the `official` version list. |
| `assets/box_art/6-X.png` ... `7-Ultra Moon.png` | Eight box-art images: copy from `A:\Dropbox\stp-projects\libraries\box art\` (X/Y are named `6-Pokemon X.png` / `6-Pokemon Y.png`) and rename to the `N-Version.png` style. |
| `assets/pkmn_icons/650.png` ... `807.png`, `dex_lookup.json` | The folder holds `1.png`..`649.png` only. Add 650-807. Form names resolve to their base number through `dex_lookup.json` (Alolan forms already do), so add keys for every Mega and gen 6/7 form name `pokemon.json` uses. Test: every `pokemon.json` key of the four pairs resolves to an existing PNG. |
| `xpr-app/src/pp_ledger.rs` | `get_generation() == 5` (TMs not consumed) -> `>= 5`. |
| `xpr-app/src/map/*`, `xpr-map/src/pack.rs` | `game_for_version` returns `None` for 3DS: the map tab says no map for this game. 3DS map packs are a later project on the Mac exporter. |
| `xpr-app/src/move_stats_server.rs` | Unchanged; 3DS routes serve empty move stats until the mappers gain `battle.move_tracking.*`. |
| `xpr-mobile/src/session/library.rs` | Version list and `gen_num` arms for 6/7; `platform()` -> "Nintendo 3DS". `cargo test -p xpr-mobile`. iOS Swift side needs nothing beyond what the JSON already drives (check the version picker). |
| `docs/rust_port/recording/gen6.md`, `gen7.md`, `README.md`, `KNOWN_ISSUES.md`, `PORT_STATUS.md`, `AGENTS.md` | Behaviour tables, mapper requirements (which mapper version, re-run `make-3ds-mappers.py` after a Poke-A-Byte update), the 3DS replay recipe (azahar folder copy), known gaps (Mega/Z, affection, O-Powers). Update `gen6plus_mappers.md` section 4 to point at section 2 here. |
| `CLAUDE.md` | A gen 6/7 line under "Game decompilation repos": no decomps exist; the references are PKHeX, pkNX and the ROM extractor in `tools/data/gen67`. |

## 10. Order of work and checkpoints

1. Phase A data + phase B core (no emulator). Checkpoint: a hand-made X route and Sun route load in the app, trainer
   battles show correct teams and exp.
2. Phase C damage calc. Checkpoint: `cargo test -p xpr-calc --test damage_cases_gen67` passes.
3. Phase D pipeline. Checkpoint: `memlog.cjs` with the router's worker reproduces the overlay's logs.
4. Phase F step 1 (behaviour tables) -> phase E recorders, with phase F steps 2-3 as the tests.
5. Phase G and the live check.

Decisions for Scott:

- Which fights count as major / gym-equivalent in gen 7 (trials have no trainer battle for most captains).
- Whether to install `pyctr` (or use `3dstool`) for ROM extraction, and whether the gen 6/7 trainer data should go
  into `pokemon-data` for the other apps too.
- Which pair goes first. Recommendation: **X/Y** (most replays, double and horde covered, badges), then Sun/Moon,
  then OR/AS and US/UM as address re-checks of their siblings.
- Whether gen 6 affection / O-Power multipliers are worth a route option, or a recorder warning is enough.
