//! Procedure education content and its utilization evidence.

pub const JSON: &str = include_str!("procedure-catalog.json");

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde::Deserialize;

    use super::JSON;

    #[derive(Deserialize)]
    struct Catalog<'a> {
        lead: &'a str,
        groups: Vec<Group<'a>>,
        sources: Vec<Source<'a>>,
        procedures: Vec<Procedure<'a>>,
    }

    #[derive(Deserialize)]
    struct Group<'a> {
        id: &'a str,
        name: &'a str,
    }

    #[derive(Deserialize)]
    struct Source<'a> {
        id: &'a str,
        title: &'a str,
        kind: &'a str,
        scope: &'a str,
        url: &'a str,
    }

    #[derive(Deserialize)]
    struct Procedure<'a> {
        id: &'a str,
        name: &'a str,
        group: &'a str,
        keywords: &'a str,
        purpose: &'a str,
        before: &'a str,
        change: &'a str,
        review: &'a str,
        case: Option<&'a str>,
        #[serde(borrow)]
        evidence: Vec<Evidence<'a>>,
    }

    #[derive(Deserialize)]
    struct Evidence<'a> {
        source: &'a str,
        basis: &'a str,
        summary: &'a str,
    }

    #[test]
    fn published_procedure_catalog_is_consistent() {
        let catalog: Catalog<'_> = serde_json::from_str(JSON).expect("valid procedure catalog");
        assert!(catalog.procedures.len() >= 36);

        let mut groups = HashSet::new();
        for group in &catalog.groups {
            assert!(!group.name.is_empty() && groups.insert(group.id));
        }
        let mut sources = HashSet::new();
        for source in &catalog.sources {
            assert!(sources.insert(source.id));
            assert!(source.url.starts_with("https://"));
            assert!(
                [source.title, source.kind, source.scope]
                    .iter()
                    .all(|s| !s.trim().is_empty())
            );
        }

        let mut ids = HashSet::new();
        let mut cases = HashSet::new();
        let mut used_sources = HashSet::new();
        for procedure in &catalog.procedures {
            assert!(ids.insert(procedure.id), "duplicate ID {}", procedure.id);
            assert!(
                groups.contains(procedure.group),
                "unknown group in {}",
                procedure.id
            );
            assert!(
                [
                    procedure.name,
                    procedure.keywords,
                    procedure.purpose,
                    procedure.before,
                    procedure.change,
                    procedure.review
                ]
                .iter()
                .all(|s| !s.trim().is_empty()),
                "incomplete {}",
                procedure.id
            );
            assert!(
                !procedure.evidence.is_empty(),
                "missing evidence for {}",
                procedure.id
            );
            for evidence in &procedure.evidence {
                assert!(
                    sources.contains(evidence.source),
                    "unknown source {}",
                    evidence.source
                );
                assert!(matches!(evidence.basis, "Procedure" | "Related category"));
                assert!(!evidence.summary.trim().is_empty());
                used_sources.insert(evidence.source);
            }
            if let Some(case) = procedure.case {
                assert!(matches!(case, "meningioma" | "schwannoma") && cases.insert(case));
            }
        }
        assert_eq!(cases, HashSet::from(["meningioma", "schwannoma"]));
        assert_eq!(used_sources, sources);
        let lead = catalog
            .procedures
            .iter()
            .find(|p| p.id == catalog.lead)
            .expect("lead procedure");
        assert_eq!(lead.case, Some("meningioma"));
    }
}
