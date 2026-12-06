use crate::model::PackageRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageFilter {
    All,
    Installed,
    Updatable,
    Held,
    Bucket(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Bucket,
    InstalledVersion,
    LatestVersion,
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortDirection {
    pub fn toggled(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PackageTableState {
    pub search_query: String,
    pub filter: PackageFilter,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    pub selected_id: Option<String>,
    pub visible_indices: Vec<usize>,
}

impl Default for PackageTableState {
    fn default() -> Self {
        Self {
            search_query: String::new(),
            filter: PackageFilter::Installed,
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            selected_id: None,
            visible_indices: Vec::new(),
        }
    }
}

impl PackageTableState {
    pub fn toggle_sort(&mut self, column: SortColumn) {
        if self.sort_column == column {
            self.sort_direction = self.sort_direction.toggled();
        } else {
            self.sort_column = column;
            self.sort_direction = SortDirection::Ascending;
        }
    }

    pub fn recompute(&mut self, rows: &[PackageRow]) {
        let query = self.search_query.trim().to_ascii_lowercase();
        self.visible_indices.clear();

        for (idx, row) in rows.iter().enumerate() {
            let filter_ok = match &self.filter {
                PackageFilter::All => true,
                PackageFilter::Installed => row.is_installed(),
                PackageFilter::Updatable => row.has_update(),
                PackageFilter::Held => row.is_held,
                PackageFilter::Bucket(b) => row.bucket.eq_ignore_ascii_case(b),
            };
            if !filter_ok {
                continue;
            }
            if !query.is_empty() {
                let matched = row.name.to_ascii_lowercase().contains(&query)
                    || row.bucket.to_ascii_lowercase().contains(&query)
                    || row.description.to_ascii_lowercase().contains(&query);
                if !matched {
                    continue;
                }
            }
            self.visible_indices.push(idx);
        }

        let col = self.sort_column;
        let dir = self.sort_direction;
        self.visible_indices.sort_by(|&a, &b| {
            let ra = &rows[a];
            let rb = &rows[b];
            let ord = match col {
                SortColumn::Name => ra.name.to_ascii_lowercase().cmp(&rb.name.to_ascii_lowercase()),
                SortColumn::Bucket => ra
                    .bucket
                    .to_ascii_lowercase()
                    .cmp(&rb.bucket.to_ascii_lowercase())
                    .then_with(|| ra.name.cmp(&rb.name)),
                SortColumn::InstalledVersion => ra
                    .installed_version
                    .as_deref()
                    .unwrap_or("")
                    .cmp(rb.installed_version.as_deref().unwrap_or("")),
                SortColumn::LatestVersion => ra.latest_version.cmp(&rb.latest_version),
                SortColumn::Status => status_rank(ra)
                    .cmp(&status_rank(rb))
                    .then_with(|| ra.name.cmp(&rb.name)),
            };
            match dir {
                SortDirection::Ascending => ord,
                SortDirection::Descending => ord.reverse(),
            }
        });
    }
}

fn status_rank(row: &PackageRow) -> u8 {
    if row.has_update() {
        0
    } else if row.is_held {
        1
    } else if row.is_installed() {
        2
    } else {
        3
    }
}

/// Argus Guide §3.3: Monotonic 8px snap for numeric/version columns to prevent jitter.
pub fn snap_numeric_width(measured_px: f32, previous_px: f32, min_px: f32) -> f32 {
    let snapped = ((measured_px.max(min_px)) / 8.0).ceil() * 8.0;
    snapped.max(previous_px)
}

/// Argus Guide §3.3: IQR-based majority width for text columns (95th percentile cap)
/// so a single ultra-long package description never blows up table layout.
pub fn compute_iqr_width(mut sample_widths: Vec<f32>, min_px: f32, max_px: f32) -> f32 {
    if sample_widths.is_empty() {
        return min_px;
    }
    sample_widths.sort_by(|a, b| a.total_cmp(b));
    let n = sample_widths.len();
    let q1 = sample_widths[n / 4];
    let q3 = sample_widths[(3 * n) / 4];
    let iqr = (q3 - q1).max(0.0);
    let upper_fence = q3 + 1.5 * iqr;
    let p95 = sample_widths[((n as f32 * 0.95).floor() as usize).min(n - 1)];
    p95.min(upper_fence).clamp(min_px, max_px)
}

#[derive(Debug, Clone, Copy)]
pub struct ColumnWidths {
    pub name: f32,
    pub bucket: f32,
    pub installed: f32,
    pub latest: f32,
    pub status: f32,
}

impl Default for ColumnWidths {
    fn default() -> Self {
        Self {
            name: 184.0,
            bucket: 112.0,
            installed: 104.0,
            latest: 104.0,
            status: 96.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_row(name: &str, bucket: &str, installed: Option<&str>, latest: &str) -> PackageRow {
        PackageRow {
            name: name.to_owned(),
            bucket: bucket.to_owned(),
            latest_version: latest.to_owned(),
            installed_version: installed.map(str::to_owned),
            description: format!("{name} tool"),
            homepage: None,
            license: None,
            architecture: "64bit".to_owned(),
            download_urls: vec![],
            hashes: vec![],
            notes: vec![],
            is_held: false,
            is_global: false,
            manifest_path: String::new(),
        }
    }

    #[test]
    fn filters_and_sorts_packages() {
        let rows = vec![
            sample_row("ripgrep", "main", Some("14.1.0"), "14.1.1"),
            sample_row("fd", "main", Some("10.2.0"), "10.2.0"),
            sample_row("argus", "scoop-overlay", None, "0.7.0"),
        ];
        let mut state = PackageTableState {
            filter: PackageFilter::Updatable,
            ..Default::default()
        };
        state.recompute(&rows);
        assert_eq!(state.visible_indices, vec![0]);

        state.filter = PackageFilter::All;
        state.search_query = "overlay".to_owned();
        state.recompute(&rows);
        assert_eq!(state.visible_indices, vec![2]);
    }

    #[test]
    fn numeric_width_snaps_monotonically_to_8px() {
        let w1 = snap_numeric_width(83.0, 0.0, 64.0);
        assert_eq!(w1, 88.0);
        let w2 = snap_numeric_width(72.0, w1, 64.0);
        assert_eq!(w2, 88.0);
    }

    #[test]
    fn iqr_width_ignores_single_outlier() {
        let mut widths = vec![120.0; 19];
        widths.push(980.0);
        let w = compute_iqr_width(widths, 96.0, 400.0);
        assert_eq!(w, 120.0);
    }
}
