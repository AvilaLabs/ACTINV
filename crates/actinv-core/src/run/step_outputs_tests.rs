//! Unit tests of the pure per-step output functions of `step_outputs.rs`, on small hand-built chains,
//! inventories and solution vectors (no `PreparedRun`, no files).
use super::*;

const FE56: (i32, i32) = (26_056, 0);
const FE57: (i32, i32) = (26_057, 0);
const CO59: (i32, i32) = (27_059, 0);

fn close(got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-12 * want.abs().max(f64::MIN_POSITIVE),
        "{got} vs {want}"
    );
}

/// A decaying (or, with `half_life` 0, stable) nuclide with the three mean decay energies.
fn nuclide(key: (i32, i32), half_life: f64, light: f64, em: f64, heavy: f64) -> decay::Nuclide {
    decay::Nuclide {
        mat: 0,
        za: key.0,
        awr: f64::from(key.0 % 1000),
        liso: key.1,
        nst: i32::from(half_life <= 0.0),
        half_life,
        d_half_life: 0.0,
        energies: vec![light, 0.0, em, 0.0, heavy],
        modes: Vec::new(),
        spectra: Vec::new(),
    }
}

/// Everything a `ChainView` borrows. The chain lists `keys`, then the leakage, unit and removal
/// states; every state sits at the position of its index.
struct Fixture {
    ch: chain::Chain,
    keep: Vec<usize>,
    pos: Vec<usize>,
    removed: Option<usize>,
    nuclides: HashMap<(i32, i32), decay::Nuclide>,
    bulk_inv: composition::IsotopeInventory,
    mode: String,
    bulk: HashMap<usize, f64>,
    tracked_reservoir: HashSet<usize>,
}

impl Fixture {
    fn new(keys: &[(i32, i32)], mode: &str) -> Self {
        let total = keys.len() + 3;
        Self {
            ch: chain::Chain {
                index: keys.iter().enumerate().map(|(g, &k)| (k, g)).collect(),
                keys: keys.to_vec(),
                lambda: vec![0.0; total],
                decay: Vec::new(),
                leak: keys.len(),
                unit: keys.len() + 1,
                n: total,
                ledger: chain::ChainLedger::default(),
            },
            keep: (0..total).collect(),
            pos: (0..total).collect(),
            removed: Some(keys.len() + 2),
            nuclides: HashMap::new(),
            bulk_inv: composition::IsotopeInventory::new(),
            mode: mode.to_owned(),
            bulk: HashMap::new(),
            tracked_reservoir: HashSet::new(),
        }
    }

    fn view(&self) -> ChainView<'_> {
        ChainView {
            ch: &self.ch,
            keep: &self.keep,
            pos: &self.pos,
            removed: self.removed,
            nuclides: &self.nuclides,
            bulk_inv: &self.bulk_inv,
            layout: StateLayout {
                pos: &self.pos,
                mode: &self.mode,
                bulk: &self.bulk,
                tracked_reservoir: &self.tracked_reservoir,
            },
        }
    }
}

fn cram16() -> Cram {
    use crate::cram_coeffs::{CRAM16_ALPHA, CRAM16_ALPHA0, CRAM16_THETA};
    Cram {
        alpha0: CRAM16_ALPHA0,
        theta: CRAM16_THETA
            .iter()
            .map(|(real, imaginary)| C64::new(*real, *imaginary))
            .collect(),
        alpha: CRAM16_ALPHA
            .iter()
            .map(|(real, imaginary)| C64::new(*real, *imaginary))
            .collect(),
    }
}

#[test]
fn atoms_of_reads_tracked_bulk_and_reservoir_states() {
    let mut fixture = Fixture::new(&[FE56, FE57, CO59, (28_058, 0)], "trace");
    fixture.bulk = HashMap::from([(0, 10.0), (1, 20.0)]);
    fixture.tracked_reservoir = HashSet::from([0]);
    fixture.pos[2] = usize::MAX;
    let y = [3.0, 4.0, 5.0, 6.0, 0.0, 0.0, 0.0];
    let layout = fixture.view().layout;
    // a tracked reservoir nuclide: its bulk plus the tracked delta
    assert_eq!(layout.atoms_of(0, &y), 13.0);
    // an untracked reservoir nuclide: the bulk alone
    assert_eq!(layout.atoms_of(1, &y), 20.0);
    // an untracked state outside the bulk
    assert_eq!(layout.atoms_of(2, &y), 0.0);
    // a tracked state outside the bulk
    assert_eq!(layout.atoms_of(3, &y), 6.0);
    fixture.mode = "coupled".into();
    assert_eq!(fixture.view().layout.atoms_of(0, &y), 3.0);
}

#[test]
fn below_floor_statistics_pin_all_four_fields() {
    // Six states, then the leakage, unit and removal sinks.
    let keys = [FE56, FE57, CO59, (28_060, 0), (28_061, 0), (28_062, 0)];
    let mut fixture = Fixture::new(&keys, "coupled");
    fixture
        .nuclides
        .insert(FE56, nuclide(FE56, 1.0, 1.0, 1.0, 1.0));
    // lambda = 2 exactly
    fixture.nuclides.insert(
        FE57,
        nuclide(FE57, std::f64::consts::LN_2 / 2.0, 5.0, 7.0, 11.0),
    );
    // alpha0 * max = 0.125 * 8 = 1: the 8 and the 1.0 are not below it, the sinks, the zero and the
    // negative are not counted, 0.5 and 0.2 are.
    let y = [8.0, 0.5, 0.2, 0.0, 1.0, -0.5, 0.3, 0.4, 0.1];
    let c = Cram {
        alpha0: 0.125,
        theta: Vec::new(),
        alpha: Vec::new(),
    };
    let (floor, count, atoms, heat) = below_floor_statistics(&fixture.view(), &y, &c);
    assert_eq!(floor, 1.0);
    assert_eq!(count, 2);
    close(atoms, 0.7);
    // only Fe57 has decay data: lambda * atoms * (light + em + heavy) * eV
    close(heat, 2.0 * 0.5 * (5.0 + 7.0 + 11.0) * EV);
}

#[test]
fn step_inventory_sums_names_activity_photon_list_and_heat() {
    let keys = [FE56, (26_057, 1), CO59, (28_060, 0), (28_061, 0)];
    let mut fixture = Fixture::new(&keys, "coupled");
    // lambda = 1 and 2 exactly
    fixture
        .nuclides
        .insert(FE56, nuclide(FE56, std::f64::consts::LN_2, 5.0, 7.0, 11.0));
    fixture.nuclides.insert(
        (26_057, 1),
        nuclide((26_057, 1), std::f64::consts::LN_2 / 2.0, 13.0, 17.0, 19.0),
    );
    // stable: listed in the inventory, no activity
    fixture
        .nuclides
        .insert(CO59, nuclide(CO59, 0.0, 1.0, 1.0, 1.0));
    // states 3 (no decay data) and 4 (zero population) are not listed; the sinks follow
    let y = [3.0, 5.0, 2.0, 7.0, 0.0, 1.0, 1.0, 1.0];
    let bulk_activity = BTreeMap::from([("Fe56".to_owned(), 5.0)]);
    let bulk_photon = vec![("Fe56".to_owned(), FE56, 100.0)];
    let out = step_inventory(
        &fixture.view(),
        &y,
        &bulk_activity,
        &bulk_photon,
        (0.0, 0.0, 0.0),
    );
    let listed: Vec<_> = out
        .inventory
        .iter()
        .map(|n| (n.nuclide.as_str(), n.Z, n.A, n.LISO, n.atoms_per_g))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("Fe56", 26, 56, 0, 3.0),
            ("Fe57m1", 26, 57, 1, 5.0),
            ("Co59", 27, 59, 0, 2.0),
        ]
    );
    // Fe56 adds its tracked 1 * 3 to the bulk 5; Fe57m1 is 2 * 5
    assert_eq!(
        out.activity,
        BTreeMap::from([("Fe56".to_owned(), 8.0), ("Fe57m1".to_owned(), 10.0)])
    );
    assert_eq!(
        out.photon_active,
        vec![
            ("Fe56".to_owned(), FE56, 103.0),
            ("Fe57m1".to_owned(), (26_057, 1), 10.0),
        ]
    );
    // heat = lambda * atoms * energy * eV, alpha from the heavy, beta from the light, gamma from the em energy
    let (alpha, beta, gamma) = (
        (3.0 * 11.0 + 10.0 * 19.0) * EV,
        (3.0 * 5.0 + 10.0 * 13.0) * EV,
        (3.0 * 7.0 + 10.0 * 17.0) * EV,
    );
    close(out.heat.alpha, alpha);
    close(out.heat.beta, beta);
    close(out.heat.gamma, gamma);
    close(out.heat.total, alpha + beta + gamma);
    // the bulk heat split is the starting point
    let again = step_inventory(
        &fixture.view(),
        &y,
        &bulk_activity,
        &bulk_photon,
        (1.0, 2.0, 3.0),
    );
    close(again.heat.alpha, 1.0 + alpha);
    close(again.heat.total, 6.0 + alpha + beta + gamma);
}

#[test]
fn gas_output_coupled_reads_the_tracked_states_and_sums_by_element() {
    let keys = [gas::H1, gas::H2, gas::H3, gas::HE3, gas::HE4, FE56];
    let mut fixture = Fixture::new(&keys, "coupled");
    fixture.bulk_inv.insert(FE56, 1.0e6);
    // H 1 + 2 + 4 = 7 and He 3 + 5 = 8: a sum differs from every product or difference
    let y = [1.0, 2.0, 4.0, 3.0, 5.0, 1.0e6, 0.0, 0.0, 0.0];
    let out = gas_output(&fixture.view(), &y);
    assert_eq!(out.initial_atoms_per_g, 1.0e6);
    for (species, atoms) in [
        (&out.H1, 1.0),
        (&out.H2, 2.0),
        (&out.H3, 4.0),
        (&out.He3, 3.0),
        (&out.He4, 5.0),
    ] {
        assert_eq!(species.atoms_per_g, atoms);
        assert_eq!(species.produced_atoms_per_g, atoms);
        assert!((species.appm - atoms).abs() < 1e-9, "{}", species.appm);
        assert!((species.inventory_appm - atoms).abs() < 1e-9);
    }
    assert!((out.H_appm - 7.0).abs() < 1e-9);
    assert!((out.He_appm - 8.0).abs() < 1e-9);
    assert!((out.H_inventory_appm - 7.0).abs() < 1e-9);
    assert!((out.He_inventory_appm - 8.0).abs() < 1e-9);
}

#[test]
fn gas_output_trace_adds_tracked_reservoirs_and_keeps_untracked_ones() {
    let keys = [gas::H1, gas::H2, gas::H3, gas::HE3, gas::HE4, FE56];
    let mut fixture = Fixture::new(&keys, "trace");
    fixture
        .bulk_inv
        .extend([(FE56, 999_600.0), (gas::H1, 100.0), (gas::H3, 300.0)]);
    fixture.bulk = HashMap::from([(0, 100.0), (2, 300.0)]);
    fixture.tracked_reservoir = HashSet::from([0]);
    let y = [50.0, 2.0, 9.0, 4.0, 8.0, 0.0, 0.0, 0.0, 0.0];
    let out = gas_output(&fixture.view(), &y);
    assert_eq!(out.initial_atoms_per_g, 1.0e6);
    // H1: a tracked reservoir, bulk 100 + tracked 50
    assert_eq!(out.H1.atoms_per_g, 150.0);
    assert_eq!(out.H1.produced_atoms_per_g, 50.0);
    // H2: not in the bulk, read directly
    assert_eq!(out.H2.atoms_per_g, 2.0);
    // H3: an untracked reservoir keeps its bulk atoms whatever the state holds
    assert_eq!(out.H3.atoms_per_g, 300.0);
    assert_eq!(out.H3.produced_atoms_per_g, 0.0);
    assert_eq!((out.He3.atoms_per_g, out.He4.atoms_per_g), (4.0, 8.0));
    assert!((out.H1.appm - 50.0).abs() < 1e-9);
    assert!((out.H1.inventory_appm - 150.0).abs() < 1e-9);
    assert!((out.H_appm - 52.0).abs() < 1e-9);
    assert!((out.H_inventory_appm - 452.0).abs() < 1e-9);
    assert!((out.He_appm - 12.0).abs() < 1e-9);
}

#[test]
fn gas_output_without_an_initial_inventory_reports_zero_appm() {
    let keys = [gas::H1, gas::H2, gas::H3, gas::HE3, gas::HE4];
    let fixture = Fixture::new(&keys, "coupled");
    let y = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let out = gas_output(&fixture.view(), &y);
    assert_eq!(out.initial_atoms_per_g, 0.0);
    assert_eq!(out.H1.atoms_per_g, 1.0);
    assert_eq!(out.H1.appm, 0.0);
    assert_eq!(out.H1.inventory_appm, 0.0);
    assert_eq!(out.H_appm, 0.0);
}

fn summary_spec() -> Spec {
    serde_json::from_value(serde_json::json!({
        "spec": "actinv-spec-1",
        "library": {"path": "synthetic.npz"},
        "decay": {"primary": "synthetic.dat"},
        "material": {"mass_g": 1.0, "basis": "wt_percent", "composition": {"Fe56": 100.0}},
        "spectrum": {"structure": "custom", "boundaries_eV": [1.0, 2.0],
                     "flux_per_group": [1.0e-2], "descending": false},
        "schedule": [{"dt": "1 s", "flux": 1.0}],
        "summary": {}
    }))
    .expect("summary spec parses")
}

#[test]
fn summary_output_resolves_atoms_initial_flags_and_leakage() {
    let mut fixture = Fixture::new(&[FE56, FE57, CO59], "trace");
    fixture
        .bulk_inv
        .extend([(FE56, 100.0), (CO59, 30.0), ((25_055, 0), 0.0)]);
    fixture.bulk = HashMap::from([(0, 100.0), (2, 30.0)]);
    fixture.tracked_reservoir = HashSet::from([0]);
    // Fe56 tracked reservoir (100 + 40), Fe57 outside the bulk (5), Co59 an untracked reservoir (30
    // whatever the state holds), leakage 2.5
    let y = [40.0, 5.0, 1000.0, 2.5, 0.0, 0.0];
    let absent = BTreeMap::from([((25_055, 0), 7.0)]);
    let spec = summary_spec();
    let summary = summary_output(&spec, &fixture.view(), &y, &absent).expect("summary requested");
    let rows: BTreeMap<String, (f64, bool)> = summary
        .nuclides
        .expect("nuclide table")
        .into_iter()
        .map(|row| (row.nuclide, (row.atoms, row.initial)))
        .collect();
    assert_eq!(
        rows,
        BTreeMap::from([
            ("Fe56".to_owned(), (140.0, true)),
            ("Fe57".to_owned(), (5.0, false)),
            ("Co59".to_owned(), (30.0, true)),
            // present in the bulk with zero atoms: not part of the initial material
            ("Mn55".to_owned(), (7.0, false)),
        ])
    );
    assert_eq!(summary.totals.leakage_atoms, 2.5);
    // a leakage state that is not tracked books nothing
    fixture.pos[3] = usize::MAX;
    let summary = summary_output(&spec, &fixture.view(), &y, &absent).unwrap();
    assert_eq!(summary.totals.leakage_atoms, 0.0);
}

#[test]
fn summary_output_is_none_without_summary_options() {
    let fixture = Fixture::new(&[FE56], "coupled");
    let mut spec = summary_spec();
    spec.summary = None;
    assert!(summary_output(
        &spec,
        &fixture.view(),
        &[1.0, 0.0, 0.0, 0.0],
        &BTreeMap::new()
    )
    .is_none());
}

#[test]
fn apply_partition_moves_the_removed_fraction_of_tracked_and_absent_atoms() {
    let keys = [FE56, FE57, CO59];
    let fixture = Fixture::new(&keys, "coupled");
    // tracked Fe 8 + 4, Co 2, the sink at position 5
    let mut y = vec![8.0, 4.0, 2.0, 0.5, 0.25, 0.0];
    let mut absent = BTreeMap::from([((26_058, 0), 4.0), ((27_060, 0), 10.0)]);
    let mut steps = Vec::new();
    let mut records = Vec::new();
    apply_partition(
        &fixture.view(),
        &[(26, 0.25)],
        2,
        false,
        &mut y,
        &mut None,
        PartitionTargets {
            absent_atoms: &mut absent,
            step_partitions: &mut steps,
            partition_records: &mut records,
        },
    );
    // Fe keeps a quarter: 6 + 3 leave the tracked states and 3 of the absent Fe58
    assert_eq!(y, vec![2.0, 1.0, 2.0, 0.5, 0.25, 12.0]);
    assert_eq!(
        absent,
        BTreeMap::from([((26_058, 0), 1.0), ((27_060, 0), 10.0)])
    );
    assert!(steps.is_empty());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["step"], 3);
    assert_eq!(records[0]["element"], "Fe");
    assert_eq!(records[0]["fraction_kept"], 0.25);
    assert_eq!(records[0]["removed_atoms_per_g"], 12.0);
    // nothing to do without a partition or without a removal sink
    let before = y.clone();
    let mut none: Vec<serde_json::Value> = Vec::new();
    apply_partition(
        &fixture.view(),
        &[],
        0,
        false,
        &mut y,
        &mut None,
        PartitionTargets {
            absent_atoms: &mut absent,
            step_partitions: &mut steps,
            partition_records: &mut none,
        },
    );
    let mut sinkless = Fixture::new(&keys, "coupled");
    sinkless.removed = None;
    apply_partition(
        &sinkless.view(),
        &[(26, 0.0)],
        0,
        false,
        &mut y,
        &mut None,
        PartitionTargets {
            absent_atoms: &mut absent,
            step_partitions: &mut steps,
            partition_records: &mut none,
        },
    );
    assert_eq!(y, before);
    assert!(none.is_empty());
}

fn route_fixture() -> Fixture {
    let mut fixture = Fixture::new(&[FE56, FE57, CO59], "coupled");
    // state 2 is not tracked; the unit state sits at position 3
    fixture.pos = vec![0, 1, usize::MAX, 2, 3, usize::MAX];
    fixture
}

#[test]
fn route_graph_splits_the_reservoir_supply_by_origin() {
    let fixture = route_fixture();
    let index_of = HashMap::from([(7, 0), (8, 1)]);
    let unit_origin_decay = vec![(0, 7, 0.5), (2, 7, 9.0), (1, 99, 4.0)];
    let unit_origin_react = vec![
        vec![(0, 7, 100.0)],
        vec![(1, 8, 2.0)],
        vec![(0, 8, 3.0), (1, 7, 5.0), (2, 7, 9.0)],
    ];
    let fission_drop = HashSet::from([(1, 7)]);
    let fission_drop_positions = HashSet::from([(0, 1)]);
    let step_feed = vec![vec![], vec![(0, 0, 7.0), (2, 0, 8.0)]];
    let routes = RouteContext {
        unit_origin_decay: &unit_origin_decay,
        unit_origin_react: &unit_origin_react,
        index_of: &index_of,
        feed_index: Some(1),
        fission_drop: &fission_drop,
        fission_drop_positions: &fission_drop_positions,
        step_feed: &step_feed,
    };
    let trip = vec![
        (0, 1, C64::new(2.0, 0.0)),
        (1, 0, C64::new(-1.0, 0.0)),
        // the unit state's row and column are the reservoir supply, not edges
        (0, 3, C64::new(5.0, 0.0)),
        (3, 0, C64::new(6.0, 0.0)),
    ];
    // spectrum 1 reads slot 2; the dropped (1, 7) edge, the untracked row and the unknown reservoir
    // contribute nothing; the reaction rate scales with the flux
    let graph = route_graph(&routes, &fixture.view(), 1, Some(1), 2.0, 4.0, &trip);
    assert_eq!(graph.duration_s, 4.0);
    assert_eq!(graph.feeds, vec![(0, 0, 0.5), (0, 1, 6.0), (0, 1, 7.0)]);
    // the position (0, 1) is dropped from the edges
    assert_eq!(graph.edges, vec![(1, 0, -1.0)]);
    // no flux: no reaction supply; the base spectrum is slot 0
    let graph = route_graph(&routes, &fixture.view(), 1, None, 0.0, 4.0, &trip);
    assert_eq!(graph.feeds, vec![(0, 0, 0.5), (0, 1, 7.0)]);
    let graph = route_graph(&routes, &fixture.view(), 1, None, 2.0, 4.0, &trip);
    assert_eq!(graph.feeds, vec![(0, 0, 0.5), (0, 0, 200.0), (0, 1, 7.0)]);
    // without a feed reservoir nothing is fed
    let routes = RouteContext {
        feed_index: None,
        ..routes
    };
    let graph = route_graph(&routes, &fixture.view(), 1, None, 0.0, 4.0, &trip);
    assert_eq!(graph.feeds, vec![(0, 0, 0.5)]);
}

#[test]
fn fission_count_increments_integrate_edge_rate_times_population() {
    let c = cram16();
    // two states with no decay: the counter rows read the populations, so the step is exact
    let induced = vec![vec![(0, 0.5)], vec![(1, 0.25)]];
    let spontaneous = [(0, 0.1), (1, 0.2)];
    let edges = FissionCountEdges {
        induced: &induced,
        spontaneous: &spontaneous,
        m: 2,
    };
    let y = [4.0, 6.0];
    // spectrum 0 reads induced slot 1: 10 s * 0.25 * flux 3 * 6 atoms; spontaneous 10 * (0.1 * 4 + 0.2 * 6)
    let (fissions, spontaneous_fissions) =
        fission_count_increments(&edges, Vec::new(), 3.0, Some(0), &y, 10.0, &c).unwrap();
    assert!((fissions - 45.0).abs() < 1e-9, "{fissions}");
    assert!(
        (spontaneous_fissions - 16.0).abs() < 1e-9,
        "{spontaneous_fissions}"
    );
    // the base spectrum reads slot 0
    let (fissions, _) =
        fission_count_increments(&edges, Vec::new(), 3.0, None, &y, 10.0, &c).unwrap();
    assert!(
        (fissions - 10.0 * 0.5 * 3.0 * 4.0).abs() < 1e-9,
        "{fissions}"
    );
    // no flux: the induced edges are not read at all
    let none = FissionCountEdges {
        induced: &[],
        spontaneous: &spontaneous,
        m: 2,
    };
    let (fissions, spontaneous_fissions) =
        fission_count_increments(&none, Vec::new(), 0.0, None, &y, 10.0, &c).unwrap();
    assert_eq!(fissions, 0.0);
    assert!((spontaneous_fissions - 16.0).abs() < 1e-9);
}

fn hashed_file() -> serde_json::Value {
    serde_json::json!({"path": "table.json", "sha256": "0".repeat(64)})
}

#[test]
fn kerma_output_ranks_heating_and_reports_coverage_and_damage_energy() {
    let table = KermaTable::from_json(
        &serde_json::json!({
            "format": "actinv-kerma-table-1",
            "source": {"citation": "synthetic", "edition": "test", "url": "local"},
            "projectile": "neutron",
            "group_structure": "test-2g",
            "boundaries_eV": [1.0e-5, 1.0, 1.0e6],
            "units": "kerma_barn_eV_per_group",
            "targets": {"Fe56": [2.0e3, 5.0e5]},
            "damage_energy_targets": {"Fe56": [1.0e3, 4.0e4]},
        })
        .to_string(),
        "neutron",
    )
    .unwrap();
    let loaded = LoadedKerma {
        options: serde_json::from_value(serde_json::json!({"table": hashed_file(), "top": 1}))
            .unwrap(),
        sha256: "0".repeat(64),
        table,
    };
    let terms = [
        KermaTerm {
            state: 0,
            key: FE56,
            watts_per_atom: 0.5,
            damage_eV_per_s_per_atom: None,
        },
        KermaTerm {
            state: 1,
            key: FE57,
            watts_per_atom: 3.0,
            damage_eV_per_s_per_atom: Some(10.0),
        },
        // a state with no atoms contributes nothing
        KermaTerm {
            state: 3,
            key: (28_058, 0),
            watts_per_atom: 100.0,
            damage_eV_per_s_per_atom: None,
        },
    ];
    let fixture = Fixture::new(&[FE56, FE57, CO59, (28_058, 0)], "coupled");
    // Fe56 4, Fe57 2, Co59 1 (uncovered), Ni58 -5 (not counted anywhere)
    let y = [4.0, 2.0, 1.0, -5.0, 0.0, 0.0, 0.0];
    let out = kerma_output(&loaded, &terms, &fixture.view(), &y, 2.0, Some(5.0));
    assert_eq!(out.flux_multiplier, 2.0);
    // 2 * 0.5 * 4 + 2 * 3 * 2
    assert_eq!(out.heating_W_per_g, 16.0);
    assert_eq!(out.heating_W_cm3, Some(80.0));
    assert_eq!(out.n_contributing_nuclides, 2);
    assert_eq!(out.top_contributors.len(), 1);
    let top = &out.top_contributors[0];
    assert_eq!(top.nuclide, "Fe57");
    assert_eq!(top.atoms_per_g, 2.0);
    assert_eq!(top.heating_W_per_g, 12.0);
    assert_eq!(top.fraction, 0.75);
    assert_eq!(out.other_heating_W_per_g, 4.0);
    // covered 4 + 2 of 4 + 2 + 1
    close(out.covered_atom_fraction, 6.0 / 7.0);
    // 2 * (10 * 2)
    assert_eq!(out.damage_energy_eV_per_g_s, Some(40.0));
}

#[test]
fn damage_output_reads_target_atoms_by_mode_and_accumulates_dpa() {
    let table = crate::damage::PreparedDamageTable::from_json(
        &serde_json::json!({
            "format": "actinv-damage-table-1",
            "source": {"citation": "test", "edition": "t", "url": "local"},
            "projectile": "neutron",
            "group_structure": "test-2g",
            "boundaries_eV": [1.0e-5, 1.0, 1.0e6],
            "units": "damage_energy_barn_eV_per_group",
            "targets": {"Fe": [2.0e3, 5.0e5]},
        })
        .to_string(),
        "neutron",
    )
    .unwrap();
    let prepared = PreparedDamage {
        options: serde_json::from_value(serde_json::json!({
            "table": hashed_file(),
            "displacement_energy_eV": {"Fe": 40.0},
        }))
        .unwrap(),
        sha256: "0".repeat(64),
        table,
    };
    let plan = crate::damage::DamagePlan {
        covered_elements: BTreeMap::from([(26, 40.0)]),
        displacement_sources: BTreeMap::from([(26, "spec")]),
        uncovered_targets: Vec::new(),
    };
    let phi = [3.0e13, 7.0e12];
    let inputs = DamageInputs {
        prepared: &prepared,
        plan: &plan,
        phi: &phi,
    };
    let per_atom = (2.0e3 * 3.0e13 + 5.0e5 * 7.0e12) * crate::power::square_cm_per_barn() * 2.0;
    let atoms_in = |mode: &str, tracked: bool, untracked_position: bool| {
        let mut fixture = Fixture::new(&[FE56], mode);
        // Co59 is not in the chain: its bulk atoms stay as they are
        fixture.bulk_inv.extend([(FE56, 100.0), (CO59, 50.0)]);
        if tracked {
            fixture.tracked_reservoir.insert(0);
        }
        if untracked_position {
            fixture.pos[0] = usize::MAX;
        }
        let y = [40.0, 0.0, 0.0, 0.0];
        let mut cumulative = DamageCumulative::default();
        let out = damage_output(
            &inputs,
            &fixture.view(),
            &y,
            2.0,
            3.0,
            None,
            &mut cumulative,
        );
        let iron = &out.elements["Fe"];
        close(iron.damage_energy_eV_per_g_s, per_atom * iron.atoms_per_g);
        // dpa rate = 0.8 * damage energy per atom / (2 E_d)
        close(out.dpa_rate_per_s, 0.8 * per_atom / 80.0);
        close(out.dpa, out.dpa_rate_per_s * 3.0);
        close(iron.dpa, iron.dpa_rate_per_s * 3.0);
        // a second step adds to the running totals
        let again = damage_output(
            &inputs,
            &fixture.view(),
            &y,
            2.0,
            3.0,
            None,
            &mut cumulative,
        );
        close(again.dpa, 2.0 * out.dpa_rate_per_s * 3.0);
        close(again.elements["Fe"].dpa, 2.0 * iron.dpa);
        iron.atoms_per_g
    };
    // coupled: the evolved state; trace: the constant reservoir, plus the tracked population when fed
    assert_eq!(atoms_in("coupled", false, false), 40.0);
    assert_eq!(atoms_in("trace", false, false), 100.0);
    assert_eq!(atoms_in("trace", true, false), 140.0);
    // an untracked state keeps its bulk atoms in either mode
    assert_eq!(atoms_in("coupled", false, true), 100.0);
}

#[test]
fn fission_output_adds_tracked_population_to_the_trace_reservoir() {
    let mut fixture = Fixture::new(&[FE56, FE57], "trace");
    fixture.bulk = HashMap::from([(0, 10.0)]);
    let prepared = PreparedSpontaneous {
        yield_inputs: Vec::new(),
        yields: HashMap::new(),
        nubar: BTreeMap::from([
            (FE56, (2.0, "test".to_owned())),
            (FE57, (3.0, "test".to_owned())),
        ]),
        nubar_inputs: Vec::new(),
    };
    let heavy_metal = fission_count::HeavyMetal {
        atoms_per_g: 1.0,
        mass_g_per_g: None,
        without_mass: Vec::new(),
    };
    // state 0: bulk 10 + tracked 4 = 14 atoms at 3 per s; state 1: a negative population counts as none
    let sf_decay_eff = [(0, 3.0), (1, 5.0)];
    let context = FissionContext {
        options: None,
        sf_nubar: Some(&prepared),
        sf_decay_eff: &sf_decay_eff,
        heavy_metal: &heavy_metal,
    };
    let y = [4.0, -1.0, 0.0, 0.0, 0.0];
    let out = fission_output(&context, &fixture.view(), &y, 0.0, 0.0).expect("requested");
    assert!(out.count.is_none());
    let source = out.spontaneous_neutron_source.expect("nu-bar supplied");
    close(source.neutrons_per_s_per_g, 3.0 * 14.0 * 2.0);
    assert_eq!(source.by_nuclide.len(), 1);
    close(source.by_nuclide["Fe56"], 84.0);
    // coupled mode reads the evolved state alone
    fixture.mode = "coupled".into();
    let out = fission_output(&context, &fixture.view(), &y, 0.0, 0.0).unwrap();
    close(
        out.spontaneous_neutron_source.unwrap().neutrons_per_s_per_g,
        3.0 * 4.0 * 2.0,
    );
    // nothing requested: no block
    let none = FissionContext {
        sf_nubar: None,
        ..context
    };
    assert!(fission_output(&none, &fixture.view(), &y, 0.0, 0.0).is_none());
}

#[test]
fn damage_output_reports_helium_per_dpa_only_once_dpa_has_accrued() {
    use actinv_data::damage_kinematic as kinematic;
    let row = kinematic::Table2Row {
        damage_energy_barn_eV: vec![4.0, 6.0],
        elastic: vec![3.0, 4.0],
        inelastic: vec![0.5, 1.0],
        disappearance: vec![0.5, 1.0],
        uncovered_xs_barn: vec![0.2, 0.3],
        uncovered_damage_upper_barn_eV: vec![10.0, 20.0],
        displacement_nrt_barn: vec![0.05, 0.07],
        displacement_arc_barn: None,
        channels: serde_json::Value::Null,
    };
    let table2 = kinematic::DamageTable2 {
        format: kinematic::TABLE_FORMAT_2.into(),
        source: kinematic::Table2Source {
            citation: "test".into(),
            edition: "t".into(),
            url: "local".into(),
        },
        projectile: "neutron".into(),
        group_structure: "test-2g".into(),
        boundaries_eV: vec![1.0e-5, 1.0, 1.0e6],
        units: kinematic::TABLE_UNITS_2.into(),
        temperature_K: Some(0.0),
        method: "kinematic".into(),
        files: vec![],
        uncovered: vec![],
        failed: vec![],
        displacement: kinematic::Table2Displacement {
            displacement_energy_eV: BTreeMap::from([("Fe".to_owned(), 40.0)]),
            arc_dpa: kinematic::Table2Arc {
                citation: "paper".into(),
                parameters: BTreeMap::new(),
            },
        },
        model: serde_json::Value::Null,
        targets: BTreeMap::from([("Fe56".to_owned(), row)]),
    };
    let table = crate::damage::PreparedDamageTable::from_json(
        &serde_json::to_string(&table2).unwrap(),
        "neutron",
    )
    .unwrap();
    let plan = table
        .plan(
            &BTreeMap::from([(FE56, 100.0)]),
            &BTreeMap::from([("Fe".to_owned(), 40.0)]),
            false,
        )
        .unwrap();
    let prepared = PreparedDamage {
        options: serde_json::from_value(serde_json::json!({
            "table": hashed_file(),
            "displacement_energy_eV": {"Fe": 40.0},
        }))
        .unwrap(),
        sha256: "0".repeat(64),
        table,
    };
    let phi = [3.0, 5.0];
    let inputs = DamageInputs {
        prepared: &prepared,
        plan: &plan,
        phi: &phi,
    };
    let species = || GasSpecies {
        atoms_per_g: 0.0,
        produced_atoms_per_g: 0.0,
        appm: 0.0,
        inventory_appm: 0.0,
    };
    let gas = GasOut {
        H1: species(),
        H2: species(),
        H3: species(),
        He3: species(),
        He4: species(),
        H_appm: 0.0,
        He_appm: 6.0,
        H_inventory_appm: 0.0,
        He_inventory_appm: 0.0,
        initial_atoms_per_g: 1.0,
    };
    let mut fixture = Fixture::new(&[FE56], "trace");
    fixture.bulk_inv.insert(FE56, 100.0);
    let y = [0.0, 0.0, 0.0, 0.0];
    let run = |flux: f64, cumulative: &mut DamageCumulative| {
        damage_output(
            &inputs,
            &fixture.view(),
            &y,
            flux,
            3.0,
            Some(&gas),
            cumulative,
        )
    };
    // no flux, no dpa: the ratio is left out rather than dividing by zero
    let idle = run(0.0, &mut DamageCumulative::default());
    assert_eq!(idle.dpa, 0.0);
    assert!(idle.recoil.unwrap().he_appm_per_dpa.is_none());
    // dpa rate = 0.8 * (4 * 3 + 6 * 5) * flux * barn / (2 * 40); a step lasts 3 s
    let mut cumulative = DamageCumulative::default();
    let first = run(2.0, &mut cumulative);
    let dpa_per_step = 3.0 * 0.8 * 42.0 * 2.0 * crate::power::square_cm_per_barn() / 80.0;
    close(first.dpa, dpa_per_step);
    close(
        first.recoil.unwrap().he_appm_per_dpa.unwrap(),
        6.0 / dpa_per_step,
    );
    // the ratio uses the cumulative linear dpa
    let second = run(2.0, &mut cumulative);
    close(second.dpa, 2.0 * dpa_per_step);
    close(
        second.recoil.unwrap().he_appm_per_dpa.unwrap(),
        3.0 / dpa_per_step,
    );
}
