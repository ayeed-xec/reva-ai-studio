use serde::Serialize;

const CATALOGUE_ROWS: u8 = 98;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Area {
    Access,
    Namespaces,
    Nodes,
    Sessions,
    Storage,
    Models,
    Serving,
    Monitoring,
    Backup,
    Troubleshoot,
}

const SPANS: [(u8, u8, Area); 12] = [
    (1, 12, Area::Access),
    (13, 13, Area::Namespaces),
    (14, 21, Area::Nodes),
    (22, 22, Area::Nodes),
    (23, 33, Area::Sessions),
    (34, 44, Area::Storage),
    (45, 51, Area::Models),
    (52, 61, Area::Serving),
    (62, 81, Area::Serving),
    (82, 91, Area::Monitoring),
    (92, 92, Area::Backup),
    (93, 98, Area::Troubleshoot),
];

const ORDER: [Area; 10] = [
    Area::Nodes,
    Area::Namespaces,
    Area::Monitoring,
    Area::Troubleshoot,
    Area::Access,
    Area::Sessions,
    Area::Storage,
    Area::Models,
    Area::Serving,
    Area::Backup,
];

#[derive(Debug, Serialize)]
pub(crate) struct AreaView {
    id: Area,
    title: &'static str,
    purpose: &'static str,
    tasks: usize,
    ready: bool,
}

impl Area {
    fn title(self) -> &'static str {
        match self {
            Self::Access => "People",
            Self::Namespaces => "Spaces",
            Self::Nodes => "Servers and GPUs",
            Self::Sessions => "Fine-tuning sessions",
            Self::Storage => "Storage",
            Self::Models => "Model and dataset files",
            Self::Serving => "Model serving",
            Self::Monitoring => "Alerts and dashboards",
            Self::Backup => "Backups",
            Self::Troubleshoot => "Fix a problem",
        }
    }

    fn purpose(self) -> &'static str {
        match self {
            Self::Access => {
                "Turn cluster access on or off for a person. This is done on the People page."
            }
            Self::Namespaces => "The separate spaces the studio runs in and what each one uses.",
            Self::Nodes => {
                "Each GPU server, its GPU shares, what runs on it, and pausing it for maintenance."
            }
            Self::Sessions => "Researchers' fine-tuning sessions and their settings.",
            Self::Storage => "Volumes, their sizes and snapshots.",
            Self::Models => "Model and dataset folders on the GPU servers.",
            Self::Serving => {
                "Which model each tier serves, switching it, adding or removing engines and their settings."
            }
            Self::Monitoring => "Alerts that are firing now and links to the dashboards.",
            Self::Backup => "Snapshots of the volumes, taken before data is removed.",
            Self::Troubleshoot => {
                "Programs that are stuck or crashing, why, their logs, and restarting a service."
            }
        }
    }

    fn ready(self) -> bool {
        matches!(
            self,
            Self::Nodes
                | Self::Namespaces
                | Self::Monitoring
                | Self::Troubleshoot
                | Self::Access
                | Self::Sessions
                | Self::Storage
                | Self::Models
                | Self::Serving
                | Self::Backup
        )
    }

    fn tasks(self) -> usize {
        (1..=CATALOGUE_ROWS)
            .filter(|&row| area_of(row) == Some(self))
            .count()
    }
}

fn area_of(row: u8) -> Option<Area> {
    SPANS
        .iter()
        .find(|&&(first, last, _)| (first..=last).contains(&row))
        .map(|&(_, _, area)| area)
}

pub(crate) fn overview() -> Vec<AreaView> {
    ORDER
        .iter()
        .map(|&area| AreaView {
            id: area,
            title: area.title(),
            purpose: area.purpose(),
            tasks: area.tasks(),
            ready: area.ready(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogue_row_belongs_to_exactly_one_area() {
        for row in 1..=CATALOGUE_ROWS {
            let owners = SPANS
                .iter()
                .filter(|&&(first, last, _)| (first..=last).contains(&row))
                .count();
            assert_eq!(owners, 1, "row {row}");
        }
    }

    #[test]
    fn the_overview_counts_all_ninety_eight_tasks_once() {
        let areas = overview();

        assert_eq!(areas.iter().map(|area| area.tasks).sum::<usize>(), 98);
        assert_eq!(areas.len(), ORDER.len());
        assert_eq!(
            areas
                .iter()
                .filter(|area| area.ready)
                .map(|area| area.id)
                .collect::<Vec<_>>(),
            [
                Area::Nodes,
                Area::Namespaces,
                Area::Monitoring,
                Area::Troubleshoot,
                Area::Access,
                Area::Sessions,
                Area::Storage,
                Area::Models,
                Area::Serving,
                Area::Backup
            ]
        );
    }
}
