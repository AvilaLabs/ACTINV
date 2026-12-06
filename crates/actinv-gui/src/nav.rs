//! Pages of the shells, their order, labels and sidebar groups. Code addresses a page by `Page`,
//! never by position, so adding a page cannot silently retarget another.
//!
//! The order is the path a user walks: Start, the numbered setup steps ending in Check & run,
//! the results (Summary first), studies that run many calculations, and tools.

/// Sidebar sections, in display order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    /// The home page.
    Start,
    /// Pages that edit the problem, in the order a calculation is set up. They pause while raw
    /// JSON edits are pending.
    Setup,
    /// Pages that read a result.
    Results,
    /// Pages that run many calculations.
    Studies,
    /// Pages that work on the whole document.
    Tools,
}

impl Group {
    /// Whether the sidebar folds the group's pages away until it is opened or one of its pages is
    /// current. The setup steps and the results are always listed.
    pub fn folds(self) -> bool {
        matches!(self, Self::Studies | Self::Tools)
    }

    /// Sidebar caption; `None` for a group listed without one.
    pub fn caption(self) -> Option<&'static str> {
        match self {
            Self::Start => None,
            Self::Setup => Some("SET UP"),
            Self::Results => Some("RESULTS"),
            Self::Studies => Some("STUDIES"),
            Self::Tools => Some("TOOLS"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Start,
    Material,
    Schedule,
    Spectrum,
    Outputs,
    CheckRun,
    Summary,
    Charts,
    Tables,
    Photons,
    Pathways,
    Waste,
    Ledger,
    Export,
    Impurities,
    Certify,
    Optimize,
    Sweep,
    Mesh,
    Compare,
    Measurements,
    Maintenance,
    Data,
    Advanced,
}

impl Page {
    /// Every page in sidebar order. Pages of one group are contiguous.
    pub const ALL: [Self; 24] = [
        Self::Start,
        Self::Material,
        Self::Schedule,
        Self::Spectrum,
        Self::Outputs,
        Self::CheckRun,
        Self::Summary,
        Self::Charts,
        Self::Tables,
        Self::Photons,
        Self::Pathways,
        Self::Waste,
        Self::Ledger,
        Self::Export,
        Self::Impurities,
        Self::Certify,
        Self::Optimize,
        Self::Sweep,
        Self::Mesh,
        Self::Compare,
        Self::Measurements,
        Self::Maintenance,
        Self::Data,
        Self::Advanced,
    ];

    /// The setup steps in the order the flow walks them.
    pub const STEPS: [Self; 5] = [
        Self::Material,
        Self::Schedule,
        Self::Spectrum,
        Self::Outputs,
        Self::CheckRun,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Material => "Material",
            Self::Schedule => "Irradiation & cooling",
            Self::Spectrum => "Source & spectrum",
            Self::Outputs => "What to compute",
            Self::CheckRun => "Check & run",
            Self::Summary => "Summary",
            Self::Charts => "Time history",
            Self::Tables => "Nuclides",
            Self::Photons => "Photons & dose",
            Self::Pathways => "Pathways",
            Self::Waste => "Waste class",
            Self::Ledger => "Evidence",
            Self::Export => "Export",
            Self::Impurities => "Impurities",
            Self::Certify => "Certify",
            Self::Optimize => "Optimize",
            Self::Sweep => "Sweep",
            Self::Mesh => "Mesh & transport",
            Self::Compare => "Compare",
            Self::Measurements => "Measurements",
            Self::Maintenance => "Maintenance",
            Self::Data => "Data",
            Self::Advanced => "Advanced JSON",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Self::Start => Group::Start,
            Self::Material | Self::Schedule | Self::Spectrum | Self::Outputs | Self::CheckRun => {
                Group::Setup
            }
            Self::Summary
            | Self::Charts
            | Self::Tables
            | Self::Photons
            | Self::Pathways
            | Self::Waste
            | Self::Ledger
            | Self::Export => Group::Results,
            Self::Impurities
            | Self::Certify
            | Self::Optimize
            | Self::Sweep
            | Self::Mesh
            | Self::Compare
            | Self::Measurements
            | Self::Maintenance => Group::Studies,
            Self::Data | Self::Advanced => Group::Tools,
        }
    }

    /// The step number of a setup page, counted from 1.
    pub fn step(self) -> Option<usize> {
        Self::STEPS.iter().position(|p| *p == self).map(|i| i + 1)
    }

    /// The setup step after this one; Check & run is the last.
    pub fn next_step(self) -> Option<Self> {
        let i = Self::STEPS.iter().position(|p| *p == self)?;
        Self::STEPS.get(i + 1).copied()
    }

    /// Pages that read the loaded result and show an empty state without one. The sidebar dims
    /// them while no result is loaded.
    pub fn needs_result(self) -> bool {
        self.group() == Group::Results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_keep_their_order_and_labels() {
        let labels: Vec<_> = Page::ALL.iter().map(|p| p.label()).collect();
        assert_eq!(
            labels,
            [
                "Start",
                "Material",
                "Irradiation & cooling",
                "Source & spectrum",
                "What to compute",
                "Check & run",
                "Summary",
                "Time history",
                "Nuclides",
                "Photons & dose",
                "Pathways",
                "Waste class",
                "Evidence",
                "Export",
                "Impurities",
                "Certify",
                "Optimize",
                "Sweep",
                "Mesh & transport",
                "Compare",
                "Measurements",
                "Maintenance",
                "Data",
                "Advanced JSON",
            ]
        );
    }

    #[test]
    fn groups_are_contiguous_and_match_the_sidebar_sections() {
        let groups: Vec<_> = Page::ALL.iter().map(|p| p.group()).collect();
        let mut expected = vec![Group::Start];
        expected.extend([Group::Setup; 5]);
        expected.extend([Group::Results; 8]);
        expected.extend([Group::Studies; 8]);
        expected.extend([Group::Tools; 2]);
        assert_eq!(groups, expected);
        assert_eq!(Group::Start.caption(), None);
        assert_eq!(Group::Setup.caption(), Some("SET UP"));
        assert_eq!(Group::Results.caption(), Some("RESULTS"));
        assert_eq!(Group::Studies.caption(), Some("STUDIES"));
        assert_eq!(Group::Tools.caption(), Some("TOOLS"));
    }

    #[test]
    fn every_page_is_listed_exactly_once() {
        for page in Page::ALL {
            assert_eq!(Page::ALL.iter().filter(|p| **p == page).count(), 1);
        }
    }

    #[test]
    fn setup_steps_are_numbered_in_sidebar_order_and_end_at_check_and_run() {
        let setup: Vec<_> = Page::ALL
            .into_iter()
            .filter(|p| p.group() == Group::Setup)
            .collect();
        assert_eq!(setup, Page::STEPS);
        for (i, page) in Page::STEPS.iter().enumerate() {
            assert_eq!(page.step(), Some(i + 1));
        }
        assert_eq!(Page::Material.next_step(), Some(Page::Schedule));
        assert_eq!(Page::Outputs.next_step(), Some(Page::CheckRun));
        assert_eq!(Page::CheckRun.next_step(), None);
        assert_eq!(Page::Summary.step(), None);
    }

    #[test]
    fn only_result_pages_need_a_result_and_summary_comes_first() {
        let needing: Vec<_> = Page::ALL.into_iter().filter(|p| p.needs_result()).collect();
        assert_eq!(
            needing,
            [
                Page::Summary,
                Page::Charts,
                Page::Tables,
                Page::Photons,
                Page::Pathways,
                Page::Waste,
                Page::Ledger,
                Page::Export,
            ]
        );
    }
}
