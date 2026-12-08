//! Per-nuclide pointwise self-shielding tables delivered through the data catalog: `actinv data fetch
//! --pointwise` and the `"pointwise_files": "catalog:<id>"` reference a run resolves. The catalog pins the
//! index; the index pins each table, so only the nuclides a run's material needs are downloaded.
use super::*;
use actinv_data::composition::{
    material_key, material_nuclide_names, natural_nuclide_names, MaterialKey,
};
use actinv_data::pointwise_index::PointwiseIndex;
use std::collections::BTreeSet;

/// One pointwise table a fetch installed or reused.
#[derive(Debug, Serialize)]
pub(crate) struct PointwiseFile {
    pub nuclide: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub status: String,
}

/// The summary `data fetch --pointwise` reports: the index, the tables and the nuclides without a table.
#[derive(Debug, Serialize)]
pub(crate) struct PointwiseSummary {
    pub schema: String,
    pub operation: String,
    pub catalog_version: String,
    pub bundle: String,
    pub root: String,
    pub index: String,
    pub downloaded: usize,
    pub reused: usize,
    pub files: Vec<PointwiseFile>,
    pub no_table: Vec<String>,
}

/// Installs one verified file: reuses it when it already verifies, otherwise downloads it (replacing a
/// damaged file only with `force`). Returns `reused`, `downloaded` or `replaced`.
fn install_verified(
    destination: &Path,
    label: &str,
    source: &DownloadSource,
    force: bool,
    downloader: &dyn Downloader,
    show_progress: bool,
) -> Result<&'static str, String> {
    let replacing = match existing_identity(destination, source.bytes, &source.sha256)? {
        ExistingFile::Valid => return Ok("reused"),
        ExistingFile::Invalid(reason) if !force => {
            return Err(format!(
                "existing {} {reason}; rerun with --force to replace it after a verified download",
                destination.display()
            ))
        }
        ExistingFile::Invalid(_) => true,
        ExistingFile::Missing => false,
    };
    if show_progress {
        eprintln!("fetching {label}");
    }
    let parent = destination
        .parent()
        .ok_or_else(|| format!("data destination {} has no parent", destination.display()))?;
    let temporary = download_source(downloader, source, parent, label, false)?;
    publish(&temporary, destination, replacing)?;
    if !matches!(
        existing_identity(destination, source.bytes, &source.sha256)?,
        ExistingFile::Valid
    ) {
        return Err(format!(
            "published data file {} failed post-publication verification",
            destination.display()
        ));
    }
    Ok(if replacing { "replaced" } else { "downloaded" })
}

/// Installs the pointwise index artifact under `root` and parses it.
fn install_index(
    artifact: &DataArtifact,
    root: &Path,
    force: bool,
    downloader: &dyn Downloader,
    show_progress: bool,
) -> Result<(PathBuf, PointwiseIndex), String> {
    if artifact.role != ArtifactRole::PointwiseIndex {
        return Err(format!(
            "catalog artifact '{}' is a {}, not a pointwise-index",
            artifact.id,
            artifact.role.name()
        ));
    }
    if artifact.source.archive_member.is_some() {
        return Err(format!(
            "pointwise index '{}' must be a direct download",
            artifact.id
        ));
    }
    let destination = destination_for(root, artifact, true)?;
    install_verified(
        &destination,
        &artifact.id,
        &artifact.source,
        force,
        downloader,
        show_progress,
    )?;
    let text = std::fs::read_to_string(&destination)
        .map_err(|error| format!("cannot read {}: {error}", destination.display()))?;
    let index = PointwiseIndex::parse(&text)
        .map_err(|error| format!("{}: {error}", destination.display()))?;
    Ok((destination, index))
}

/// Installs the named tables beside the index, each held to the index's size and SHA-256.
fn install_tables(
    index: &PointwiseIndex,
    index_path: &Path,
    nuclides: &[String],
    force: bool,
    downloader: &dyn Downloader,
    show_progress: bool,
) -> Result<Vec<PointwiseFile>, String> {
    let directory = index_path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", index_path.display()))?;
    let mut files = Vec::with_capacity(nuclides.len());
    for nuclide in nuclides {
        let entry = index
            .tables
            .get(nuclide)
            .ok_or_else(|| format!("the pointwise index has no table for {nuclide}"))?;
        let destination = directory.join(&entry.file);
        let source = DownloadSource {
            url: entry.url.clone(),
            bytes: entry.bytes,
            sha256: entry.sha256.clone(),
            archive_member: None,
        };
        let status = install_verified(
            &destination,
            &format!("pointwise table {nuclide}"),
            &source,
            force,
            downloader,
            show_progress,
        )?;
        files.push(PointwiseFile {
            nuclide: nuclide.clone(),
            path: destination.display().to_string(),
            bytes: entry.bytes,
            sha256: entry.sha256.clone(),
            status: status.into(),
        });
    }
    Ok(files)
}

/// Resolves a `--pointwise` list (`all`, or element symbols and nuclide names separated by commas) against
/// the index: the nuclides with a table, and those requested without one. An unknown name is an error.
fn select_tables(list: &str, index: &PointwiseIndex) -> Result<(Vec<String>, Vec<String>), String> {
    if list == "all" {
        return Ok((index.tables.keys().cloned().collect(), Vec::new()));
    }
    let mut requested = BTreeSet::new();
    for token in list.split(',') {
        match material_key(token.trim()) {
            Ok(MaterialKey::Element(symbol)) => {
                let names = natural_nuclide_names(&symbol);
                if names.is_empty() {
                    return Err(format!(
                        "element '{token}' has no natural isotopes; name its nuclides, for example Tc99"
                    ));
                }
                requested.extend(names);
            }
            Ok(MaterialKey::Nuclide { canonical, .. }) => {
                requested.insert(canonical);
            }
            Err(error) => return Err(format!("--pointwise: {error}")),
        }
    }
    let (covered, missing) = requested
        .into_iter()
        .partition(|name| index.tables.contains_key(name));
    Ok((covered, missing))
}

fn pointwise_artifact<'a>(
    catalog: &'a DataCatalog,
    bundle: &DataBundle,
) -> Result<&'a DataArtifact, String> {
    for id in &bundle.artifacts {
        let artifact = catalog.artifact(id)?;
        if artifact.role == ArtifactRole::PointwiseIndex {
            return Ok(artifact);
        }
    }
    Err(format!("bundle {} has no pointwise tables", bundle.id))
}

fn fetch_pointwise_with(
    catalog: &DataCatalog,
    bundle_id: Option<&str>,
    output: &Path,
    list: &str,
    force: bool,
    downloader: &dyn Downloader,
    show_progress: bool,
) -> Result<PointwiseSummary, String> {
    catalog.validate()?;
    let bundle = catalog.bundle(bundle_id)?;
    let artifact = pointwise_artifact(catalog, bundle)?;
    let root = prepare_root(output, &catalog.catalog_version)?;
    let (index_path, index) = install_index(artifact, &root, force, downloader, show_progress)?;
    let (wanted, no_table) = select_tables(list, &index)?;
    if show_progress && !no_table.is_empty() {
        eprintln!("no table: {}", no_table.join(", "));
    }
    let files = install_tables(
        &index,
        &index_path,
        &wanted,
        force,
        downloader,
        show_progress,
    )?;
    let downloaded = files.iter().filter(|file| file.status != "reused").count();
    Ok(PointwiseSummary {
        schema: "actinv-pointwise-fetch-1".into(),
        operation: "fetch".into(),
        catalog_version: catalog.catalog_version.clone(),
        bundle: bundle.id.clone(),
        root: root.display().to_string(),
        index: index_path.display().to_string(),
        downloaded,
        reused: files.len() - downloaded,
        files,
        no_table,
    })
}

/// Fetches the pointwise tables named by `list` (`all`, or comma-separated element symbols and nuclide
/// names) of a catalog bundle (the default bundle when `bundle_id` is `None`) into `output`.
pub(crate) fn fetch_pointwise(
    bundle_id: Option<&str>,
    output: &Path,
    list: &str,
    force: bool,
) -> Result<PointwiseSummary, String> {
    let catalog = embedded_catalog()?;
    fetch_pointwise_with(
        &catalog,
        bundle_id,
        output,
        list,
        force,
        &LazyNetworkDownloader(std::sync::OnceLock::new()),
        true,
    )
}

/// A network downloader created on first use, so a run that needs no download builds no HTTP agent.
struct LazyNetworkDownloader(std::sync::OnceLock<NetworkDownloader>);

impl Downloader for LazyNetworkDownloader {
    fn open(&self, source: &DownloadSource) -> Result<Download, String> {
        self.0.get_or_init(NetworkDownloader::new).open(source)
    }
}

/// Replaces every `self_shielding.mixture.pointwise_files` given as `"catalog:<artifact-id>"` with the
/// tables of the problem's material, fetching what is missing. Arrays pass through unchanged.
pub(crate) fn expand_pointwise_references(
    value: &mut serde_json::Value,
    catalog: &DataCatalog,
    root: &Path,
) -> Result<(), String> {
    let downloader = LazyNetworkDownloader(std::sync::OnceLock::new());
    expand_pointwise_references_with(value, catalog, root, &downloader, true)
}

fn expand_pointwise_references_with(
    value: &mut serde_json::Value,
    catalog: &DataCatalog,
    root: &Path,
    downloader: &dyn Downloader,
    show_progress: bool,
) -> Result<(), String> {
    walk(value, None, &mut |reference, composition| {
        expand_reference(
            reference,
            composition,
            catalog,
            root,
            downloader,
            show_progress,
        )
    })
}

/// The callback `walk` hands each string reference and its material composition to.
type ExpandReference<'a> =
    dyn FnMut(&str, Option<&serde_json::Value>) -> Result<Vec<serde_json::Value>, String> + 'a;

/// Visits every object, handing `expand` each string `pointwise_files` together with the nearest
/// enclosing `material.composition`, and stores the array it returns.
fn walk(
    value: &mut serde_json::Value,
    inherited: Option<&serde_json::Value>,
    expand: &mut ExpandReference<'_>,
) -> Result<(), String> {
    match value {
        serde_json::Value::Object(map) => {
            let own = map
                .get("material")
                .and_then(|material| material.get("composition"))
                .cloned();
            let composition = own.as_ref().or(inherited);
            if let Some(serde_json::Value::Object(mixture)) = map
                .get_mut("self_shielding")
                .and_then(|shielding| shielding.get_mut("mixture"))
            {
                if let Some(serde_json::Value::String(reference)) = mixture.get("pointwise_files") {
                    let files = expand(&reference.clone(), composition)?;
                    mixture.insert("pointwise_files".into(), serde_json::Value::Array(files));
                }
            }
            for child in map.values_mut() {
                walk(child, composition, expand)?;
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            for item in items {
                walk(item, inherited, expand)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn expand_reference(
    reference: &str,
    composition: Option<&serde_json::Value>,
    catalog: &DataCatalog,
    root: &Path,
    downloader: &dyn Downloader,
    show_progress: bool,
) -> Result<Vec<serde_json::Value>, String> {
    let id = reference.strip_prefix("catalog:").ok_or_else(|| {
        format!(
            "self_shielding.mixture.pointwise_files must be an array or \"catalog:<artifact-id>\", not \"{reference}\""
        )
    })?;
    let artifact = catalog.artifact(id)?;
    if artifact.role != ArtifactRole::PointwiseIndex {
        return Err(format!(
            "catalog artifact '{id}' is a {}, not a pointwise-index",
            artifact.role.name()
        ));
    }
    let composition = composition.ok_or_else(|| {
        format!(
            "self_shielding.mixture.pointwise_files \"catalog:{id}\" needs a material.composition in the \
             same problem to know which nuclides to fetch"
        )
    })?;
    let composition: BTreeMap<String, f64> =
        serde_json::from_value(composition.clone()).map_err(|error| {
            format!("cannot read material.composition for pointwise tables: {error}")
        })?;
    let names = material_nuclide_names(&composition)?;
    real_directory_path(root, true)?;
    let (index_path, index) = install_index(artifact, root, false, downloader, show_progress)
        .map_err(|error| format!("pointwise index '{id}' is not available: {error}"))?;
    let covered: Vec<String> = names
        .into_iter()
        .filter(|name| index.tables.contains_key(name))
        .collect();
    let files = install_tables(
        &index,
        &index_path,
        &covered,
        false,
        downloader,
        show_progress,
    )?;
    Ok(files
        .into_iter()
        .map(|file| serde_json::json!({"path": file.path, "sha256": file.sha256}))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct FakeDownloader {
        payloads: BTreeMap<String, Vec<u8>>,
    }

    impl Downloader for FakeDownloader {
        fn open(&self, source: &DownloadSource) -> Result<Download, String> {
            let bytes = self
                .payloads
                .get(&source.url)
                .ok_or_else(|| format!("planted download failure for {}", source.url))?
                .clone();
            Ok(Download {
                content_length: Some(bytes.len() as u64),
                reader: Box::new(Cursor::new(bytes)),
            })
        }
    }

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let nonce = TEMPORARY_NONCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "actinv-pointwise-test-{label}-{}-{nonce}",
                std::process::id()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn hash_bytes(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn direct_artifact(id: &str, role: ArtifactRole, path: &str, bytes: &[u8]) -> DataArtifact {
        let sha256 = hash_bytes(bytes);
        DataArtifact {
            id: id.into(),
            role,
            path: path.into(),
            bytes: bytes.len() as u64,
            sha256: sha256.clone(),
            licence: "test-only".into(),
            source: DownloadSource {
                url: format!("https://fixtures.invalid/{id}"),
                bytes: bytes.len() as u64,
                sha256,
                archive_member: None,
            },
        }
    }

    const TABLES: [&str; 5] = ["Fe54", "Fe56", "W182", "W184", "Ta180m1"];

    fn table_bytes(nuclide: &str) -> Vec<u8> {
        format!("table of {nuclide}").into_bytes()
    }

    /// A neutron bundle with a pointwise index of five tables; the downloader serves all of them.
    fn fixture(with_index: bool) -> (DataCatalog, FakeDownloader) {
        let mut tables = serde_json::Map::new();
        let mut payloads = BTreeMap::new();
        for nuclide in TABLES {
            let bytes = table_bytes(nuclide);
            let url = format!("https://fixtures.invalid/tables/{nuclide}");
            tables.insert(
                nuclide.into(),
                serde_json::json!({
                    "file": format!("{nuclide}.npz"),
                    "bytes": bytes.len(),
                    "sha256": hash_bytes(&bytes),
                    "url": url,
                }),
            );
            payloads.insert(url, bytes);
        }
        let index_bytes = serde_json::json!({
            "format": "actinv-pointwise-index-1",
            "groups": "fispact-709",
            "temperature_K": 293.6,
            "library_sha256": hash_bytes(b"library"),
            "tables": tables,
        })
        .to_string()
        .into_bytes();
        let mut fixtures = vec![
            (
                "library",
                ArtifactRole::ActivationLibrary,
                "activation/test.npz",
                b"library".to_vec(),
            ),
            (
                "library-index",
                ArtifactRole::ActivationIndex,
                "activation/test_index.json",
                b"index".to_vec(),
            ),
            (
                "primary",
                ArtifactRole::DecayPrimary,
                "decay/primary.dat",
                b"primary".to_vec(),
            ),
            (
                "fallback",
                ArtifactRole::DecayFallback,
                "decay/fallback.dat",
                b"fallback".to_vec(),
            ),
            (
                "notice",
                ArtifactRole::Notice,
                "NOTICE.md",
                b"notice".to_vec(),
            ),
        ];
        if with_index {
            fixtures.push((
                "pointwise-index",
                ArtifactRole::PointwiseIndex,
                "pointwise/index.json",
                index_bytes,
            ));
        }
        let artifacts: Vec<_> = fixtures
            .iter()
            .map(|(id, role, path, bytes)| direct_artifact(id, *role, path, bytes))
            .collect();
        for (artifact, (_, _, _, bytes)) in artifacts.iter().zip(&fixtures) {
            payloads.insert(artifact.source.url.clone(), bytes.clone());
        }
        let catalog = DataCatalog {
            schema: "actinv-data-catalog-1".into(),
            catalog_version: "1.0.0".into(),
            default_bundle: "test-neutron".into(),
            release_url: "https://fixtures.invalid/release".into(),
            notice: "NOTICE.md".into(),
            bundles: vec![DataBundle {
                id: "test-neutron".into(),
                description: "Test neutron data".into(),
                projectile: "neutron".into(),
                groups: "fispact-709".into(),
                temperature_k: 293.6,
                artifacts: artifacts
                    .iter()
                    .map(|artifact| artifact.id.clone())
                    .collect(),
            }],
            artifacts,
        };
        (catalog, FakeDownloader { payloads })
    }

    fn statuses(summary: &PointwiseSummary) -> Vec<(&str, &str)> {
        summary
            .files
            .iter()
            .map(|file| (file.nuclide.as_str(), file.status.as_str()))
            .collect()
    }

    #[test]
    fn the_embedded_catalog_still_validates_with_the_pointwise_role() {
        embedded_catalog().unwrap().validate().unwrap();
    }

    #[test]
    fn fetch_installs_the_requested_tables_and_lists_nuclides_without_one() {
        let (catalog, downloader) = fixture(true);
        let output = TestDirectory::new("fetch");
        let first = fetch_pointwise_with(
            &catalog,
            None,
            &output.0,
            "Fe,W182,H",
            false,
            &downloader,
            false,
        )
        .unwrap();
        assert_eq!(
            statuses(&first),
            [
                ("Fe54", "downloaded"),
                ("Fe56", "downloaded"),
                ("W182", "downloaded")
            ]
        );
        assert_eq!(first.no_table, ["Fe57", "Fe58", "H1", "H2"]);
        assert_eq!((first.downloaded, first.reused), (3, 0));
        let directory = output.0.join("v1.0.0").join("pointwise");
        assert_eq!(
            std::fs::read(directory.join("Fe56.npz")).unwrap(),
            table_bytes("Fe56")
        );
        assert!(!directory.join("W184.npz").exists());

        let second = fetch_pointwise_with(
            &catalog,
            None,
            &output.0,
            "Fe56,w182",
            false,
            &downloader,
            false,
        )
        .unwrap();
        assert_eq!((second.downloaded, second.reused), (0, 2));
    }

    #[test]
    fn fetch_all_installs_every_table_and_force_replaces_a_damaged_one() {
        let (catalog, downloader) = fixture(true);
        let output = TestDirectory::new("all");
        let all = fetch_pointwise_with(&catalog, None, &output.0, "all", false, &downloader, false)
            .unwrap();
        assert_eq!(all.files.len(), 5);
        assert!(all.no_table.is_empty());
        let damaged = output.0.join("v1.0.0/pointwise/Ta180m1.npz");
        std::fs::write(&damaged, b"damaged!").unwrap();
        let error =
            fetch_pointwise_with(&catalog, None, &output.0, "Ta", false, &downloader, false)
                .unwrap_err();
        assert!(error.contains("--force"), "{error}");
        let repaired =
            fetch_pointwise_with(&catalog, None, &output.0, "Ta", true, &downloader, false)
                .unwrap();
        assert_eq!(statuses(&repaired), [("Ta180m1", "replaced")]);
        assert_eq!(std::fs::read(&damaged).unwrap(), table_bytes("Ta180m1"));
    }

    #[test]
    fn fetch_refuses_unknown_names_and_bundles_without_tables() {
        let (catalog, downloader) = fixture(true);
        let output = TestDirectory::new("errors");
        for list in ["Zz", "Fe,Qq99", "Fe,", "Tc"] {
            assert!(
                fetch_pointwise_with(&catalog, None, &output.0, list, false, &downloader, false)
                    .is_err(),
                "{list}"
            );
        }
        let (bare, downloader) = fixture(false);
        let error = fetch_pointwise_with(&bare, None, &output.0, "Fe", false, &downloader, false)
            .unwrap_err();
        assert_eq!(error, "bundle test-neutron has no pointwise tables");
    }

    #[test]
    fn a_tampered_download_is_refused_and_nothing_is_installed() {
        let (catalog, mut downloader) = fixture(true);
        downloader.payloads.insert(
            "https://fixtures.invalid/tables/Fe56".into(),
            b"table of Fe5X".to_vec(),
        );
        let output = TestDirectory::new("tamper");
        let error =
            fetch_pointwise_with(&catalog, None, &output.0, "Fe56", false, &downloader, false)
                .unwrap_err();
        assert!(error.contains("SHA-256"), "{error}");
        assert!(!output.0.join("v1.0.0/pointwise/Fe56.npz").exists());
    }

    fn problem(composition: serde_json::Value, pointwise: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "material": {"composition": composition},
            "self_shielding": {"mixture": {"pointwise_files": pointwise}},
        })
    }

    #[test]
    fn a_catalog_reference_expands_to_the_material_tables_sorted_and_sha_pinned() {
        let (catalog, mut downloader) = fixture(true);
        // Only the material's nuclides may be downloaded: Fe54 and W184 would fail here.
        downloader
            .payloads
            .remove("https://fixtures.invalid/tables/Fe54");
        downloader
            .payloads
            .remove("https://fixtures.invalid/tables/W184");
        let output = TestDirectory::new("expand");
        let root = output.0.join("v1.0.0");
        let mut value = problem(
            serde_json::json!({"W182": 20.0, "Fe56": 70.0, "H": 10.0}),
            "catalog:pointwise-index".into(),
        );
        expand_pointwise_references_with(&mut value, &catalog, &root, &downloader, false).unwrap();
        let files = value["self_shielding"]["mixture"]["pointwise_files"]
            .as_array()
            .unwrap();
        let directory = root.join("pointwise");
        assert_eq!(
            *files,
            [
                serde_json::json!({
                    "path": directory.join("Fe56.npz").display().to_string(),
                    "sha256": hash_bytes(&table_bytes("Fe56")),
                }),
                serde_json::json!({
                    "path": directory.join("W182.npz").display().to_string(),
                    "sha256": hash_bytes(&table_bytes("W182")),
                }),
            ]
        );
        assert!(directory.join("W182.npz").is_file());
        // The expanded document is a plain array: resolving again changes nothing and fetches nothing.
        let expanded = value.clone();
        let offline = FakeDownloader {
            payloads: BTreeMap::new(),
        };
        expand_pointwise_references_with(&mut value, &catalog, &root, &offline, false).unwrap();
        assert_eq!(value, expanded);
    }

    #[test]
    fn an_element_expands_over_its_natural_nuclides_and_uncovered_ones_are_omitted() {
        let (catalog, mut downloader) = fixture(true);
        downloader
            .payloads
            .remove("https://fixtures.invalid/tables/W184");
        let output = TestDirectory::new("element");
        let root = output.0.join("v1.0.0");
        let mut value = problem(
            serde_json::json!({"Fe": 90.0, "Ta": 5.0, "W182": 5.0}),
            "catalog:pointwise-index".into(),
        );
        expand_pointwise_references_with(&mut value, &catalog, &root, &downloader, false).unwrap();
        let nuclides: Vec<String> = value["self_shielding"]["mixture"]["pointwise_files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|file| {
                let path = file["path"].as_str().unwrap();
                Path::new(path)
                    .file_stem()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(nuclides, ["Fe54", "Fe56", "Ta180m1", "W182"]);
    }

    #[test]
    fn tampered_tables_unreadable_references_and_missing_material_are_refused() {
        let (catalog, downloader) = fixture(true);
        let output = TestDirectory::new("refuse");
        let root = output.0.join("v1.0.0");
        let reference = || {
            problem(
                serde_json::json!({"Fe56": 100.0}),
                "catalog:pointwise-index".into(),
            )
        };

        let mut value = reference();
        expand_pointwise_references_with(&mut value, &catalog, &root, &downloader, false).unwrap();
        std::fs::write(root.join("pointwise/Fe56.npz"), b"table of Fe5X").unwrap();
        let mut value = reference();
        let error =
            expand_pointwise_references_with(&mut value, &catalog, &root, &downloader, false)
                .unwrap_err();
        assert!(error.contains("rerun with --force"), "{error}");

        let mut value = problem(serde_json::json!({"Fe56": 100.0}), "not-catalog".into());
        let error =
            expand_pointwise_references_with(&mut value, &catalog, &root, &downloader, false)
                .unwrap_err();
        assert!(error.contains("catalog:<artifact-id>"), "{error}");

        let mut value = problem(serde_json::json!({"Fe56": 100.0}), "catalog:library".into());
        let error =
            expand_pointwise_references_with(&mut value, &catalog, &root, &downloader, false)
                .unwrap_err();
        assert!(error.contains("not a pointwise-index"), "{error}");

        let mut value = serde_json::json!({
            "self_shielding": {"mixture": {"pointwise_files": "catalog:pointwise-index"}}
        });
        let error =
            expand_pointwise_references_with(&mut value, &catalog, &root, &downloader, false)
                .unwrap_err();
        assert!(error.contains("material.composition"), "{error}");

        let offline = FakeDownloader {
            payloads: BTreeMap::new(),
        };
        let fresh = TestDirectory::new("offline");
        let mut value = reference();
        let error = expand_pointwise_references_with(
            &mut value,
            &catalog,
            &fresh.0.join("v1.0.0"),
            &offline,
            false,
        )
        .unwrap_err();
        assert!(
            error.contains("pointwise index 'pointwise-index' is not available"),
            "{error}"
        );
    }

    #[test]
    fn an_array_of_files_is_left_untouched() {
        let (catalog, downloader) = fixture(true);
        let output = TestDirectory::new("array");
        let mut value = problem(
            serde_json::json!({"Fe56": 100.0}),
            serde_json::json!([{"path": "/data/Fe56.npz", "sha256": "ab"}]),
        );
        let before = value.clone();
        expand_pointwise_references_with(&mut value, &catalog, &output.0, &downloader, false)
            .unwrap();
        assert_eq!(value, before);
    }
}
