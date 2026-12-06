//! Physical constants, the PURR data tables, and the deterministic stratified-quantile draw stream.

pub(super) const PI: f64 = std::f64::consts::PI;
pub(super) const EV_ERG: f64 = 1.602_176_634e-12; // erg per eV (exact, SI 2019)
pub(super) const CLIGHT: f64 = 2.997_924_58e10; // cm/s
pub(super) const AMASSN_AMU: f64 = 1.008_664_915_95; // neutron mass in amu
pub(super) const AMU_G: f64 = 931.494_102_42e6 * EV_ERG / (CLIGHT * CLIGHT); // g per amu
pub(super) const HBAR_ERG_S: f64 = 6.582_119_569e-16 * EV_ERG; // erg s
/// PURR's parameter-extraction temperature (K).
pub const TREF_K: f64 = 300.0;
pub(super) const CON1: f64 = 2901.34; // unresx Doppler-width constant
pub(super) const SIGMIN: f64 = 1.0e-5; // rdf3un competition threshold (barns)

/// PURR wave number: k = CWAVEN * (A/(A+1)) * sqrt(E[eV]); k carries the 1e-12
/// meter-to-barn scale inside the 4*pi/k^2 prefactors exactly as PURR computes.
pub(super) fn cwaven() -> f64 {
    (2.0 * AMASSN_AMU * AMU_G * EV_ERG).sqrt() * 1.0e-12 / HBAR_ERG_S
}

/// PURR's egridu unresolved-node densification grid (78 points).
pub(super) const EGRIDU: [f64; 78] = [
    1.0e1, 1.25e1, 1.5e1, 1.7e1, 2.0e1, 2.5e1, 3.0e1, 3.5e1, 4.0e1, 5.0e1, 6.0e1, 7.2e1, 8.5e1,
    1.0e2, 1.25e2, 1.5e2, 1.7e2, 2.0e2, 2.5e2, 3.0e2, 3.5e2, 4.0e2, 5.0e2, 6.0e2, 7.2e2, 8.5e2,
    1.0e3, 1.25e3, 1.5e3, 1.7e3, 2.0e3, 2.5e3, 3.0e3, 3.5e3, 4.0e3, 5.0e3, 6.0e3, 7.2e3, 8.5e3,
    1.0e4, 1.25e4, 1.5e4, 1.7e4, 2.0e4, 2.5e4, 3.0e4, 3.5e4, 4.0e4, 5.0e4, 6.0e4, 7.2e4, 8.5e4,
    1.0e5, 1.25e5, 1.5e5, 1.7e5, 2.0e5, 2.5e5, 3.0e5, 3.5e5, 4.0e5, 5.0e5, 6.0e5, 7.2e5, 8.5e5,
    1.0e6, 1.25e6, 1.5e6, 1.7e6, 2.0e6, 2.5e6, 3.0e6, 3.5e6, 4.0e6, 5.0e6, 6.0e6, 7.2e6, 8.5e6,
];

/// ladr2's discrete chi-square quantile table, transcribed row-major:
/// `CHISQ[n][dof]` for draw bin n in 0..20 and degrees of freedom dof in 0..4.
pub(super) const CHISQ: [[f64; 4]; 20] = [
    [1.31003e-3, 0.0508548, 0.206832, 0.459462],
    [9.19501e-3, 0.156167, 0.470719, 0.893735],
    [0.0250905, 0.267335, 0.691933, 1.21753],
    [0.049254, 0.38505, 0.901674, 1.50872],
    [0.0820892, 0.510131, 1.10868, 1.78605],
    [0.124169, 0.643564, 1.31765, 2.05854],
    [0.176268, 0.786543, 1.53193, 2.33194],
    [0.239417, 0.940541, 1.75444, 2.61069],
    [0.314977, 1.1074, 1.98812, 2.89878],
    [0.404749, 1.28947, 2.23621, 3.20032],
    [0.511145, 1.48981, 2.50257, 3.51995],
    [0.637461, 1.71249, 2.79213, 3.86331],
    [0.788315, 1.96314, 3.11143, 4.23776],
    [0.970419, 2.24984, 3.46967, 4.65345],
    [1.194, 2.58473, 3.88053, 5.12533],
    [1.47573, 2.98744, 4.36586, 5.67712],
    [1.84547, 3.49278, 4.96417, 6.35044],
    [2.36522, 4.17238, 5.75423, 7.22996],
    [3.20371, 5.21888, 6.94646, 8.541],
    [5.58201, 7.99146, 10.0048, 11.8359],
];

/// gnrx's MC2-2 quadrature weights (Fortran column-major transcribed to
/// `[point][dof]` with dof in 0..4).
pub(super) const QW: [[f64; 4]; 10] = [
    [0.11120413, 0.033773418, 3.3376214e-4, 1.7623788e-3],
    [0.23546798, 0.079932171, 0.018506108, 0.021517749],
    [0.28440987, 0.12835937, 0.12309946, 0.080979849],
    [0.22419127, 0.17652616, 0.29918923, 0.18797998],
    [0.10967668, 0.21347043, 0.33431475, 0.30156335],
    [0.030493789, 0.21154965, 0.17766657, 0.29616091],
    [0.0042930874, 0.13365186, 0.042695894, 0.10775649],
    [2.5827047e-4, 0.022630659, 4.0760575e-3, 2.5171914e-3],
    [4.9031965e-6, 1.6313638e-5, 1.1766115e-4, 8.9630388e-10],
    [1.4079206e-8, 2.745383e-31, 5.0989546e-7, 0.0],
];

/// gnrx's MC2-2 quadrature points (same layout as [`QW`]).
pub(super) const QP: [[f64; 4]; 10] = [
    [3.0013465e-3, 1.3219203e-2, 1.0004488e-3, 0.013219203],
    [7.8592886e-2, 7.2349624e-2, 0.026197629, 0.072349624],
    [0.43282415, 0.19089473, 0.14427472, 0.19089473],
    [1.3345267, 0.39528842, 0.44484223, 0.39528842],
    [3.0481846, 0.74083443, 1.0160615, 0.74083443],
    [5.8263198, 1.3498293, 1.9421066, 1.3498293],
    [9.9452656, 2.5297983, 3.3150885, 2.5297983],
    [15.782128, 5.2384894, 5.2607092, 5.2384894],
    [23.996824, 13.821772, 7.9989414, 13.821772],
    [36.216208, 75.647525, 12.072069, 75.647525],
];

// ---------------------------------------------------------------------------
// Deterministic stratified-quantile draw stream (replaces PURR's rann).
//
// Draw j of a stream returns ((offset + j*STEP) mod N + 1/2)/N with odd STEP:
// a fixed permutation of the N-point stratified quantile grid — every quantile
// is consumed exactly once per N draws, in a deterministic stream order. The
// declared N, STEP and offset rule are recorded in the emitted table's method
// block; there is no RNG state anywhere in the build.
// ---------------------------------------------------------------------------

/// Declared stratified-grid size for ladder draw streams.
pub const NSTRAT: usize = 8192;
/// Permutation step; odd, hence coprime with NSTRAT, and chosen as
/// `round(NSTRAT/phi^2)` (the golden-ratio conjugate) so each stream's
/// quantile walk is low-discrepancy — steps near N/2 or N/3 collapse
/// consecutive draws onto degenerate residues.
pub const STRAT_STEP: usize = 3127;
/// Ladder count per energy node (PURR's nladr convention).
pub const NLADR: usize = 64;
/// Observation-grid points over the estimator window (PURR's nsamp analogue).
pub const NGRID: usize = 8192;
/// Probability-table bins (the FENDL deck value).
pub const NBIN: usize = 20;
/// Maximum resonances per ladder (PURR's nermax).
pub const NERMAX: usize = 1000;

pub(super) struct Stratified {
    state: usize,
    offset: usize,
}

impl Stratified {
    /// One stream per (ladder, sequence, draw purpose). The purpose lane
    /// decorrelates consecutive draws: a resonance's position and width
    /// quantiles must sample the product distribution, not a 1D lattice —
    /// a single interleaved stream locks draw j and j+1 to a fixed u-offset.
    pub(super) fn new(ladder: usize, sequence: usize, purpose: usize) -> Self {
        let offset = (ladder * 4096 + sequence * 977 + purpose * 311) % NSTRAT;
        Self { state: 0, offset }
    }
    pub(super) fn draw(&mut self) -> f64 {
        let j = self.state;
        self.state += 1;
        ((self.offset + j * STRAT_STEP) % NSTRAT) as f64 / NSTRAT as f64 + 0.5 / NSTRAT as f64
    }
}

/// PURR's `sigfig`: round to `ndig` significant figures, then shade by `idig`
/// last-place units, times a fixed bias.
pub(super) fn sigfig(x: f64, ndig: i32, idig: i32) -> f64 {
    const BIAS: f64 = 1.000_000_000_000_1;
    if x == 0.0 {
        return 0.0;
    }
    let aa = x.abs().log10();
    let mut ipwr = aa as i32;
    if aa < 0.0 {
        ipwr -= 1;
    }
    ipwr = ndig - 1 - ipwr;
    let ten = 10.0f64;
    let mut ii = (x * ten.powi(ipwr) + ten.powi(ndig - 11)).round() as i64;
    if ii >= 10i64.pow(ndig as u32) {
        ii /= 10;
        ipwr -= 1;
    }
    ii += i64::from(idig);
    ii as f64 * ten.powi(-ipwr) * BIAS
}
