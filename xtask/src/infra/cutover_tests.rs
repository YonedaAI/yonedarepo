//! The prod cutover: the new prod spec, retired names (orphans and prune), host moves and
//! not-yet-created D1 databases.
use super::hosts;
use super::inventory::{self, Deployable};
use super::live::Live;
use super::plan::{Action, effective_lock};
use super::prune::{deletions, refusal, unresolved};
use super::retired::{Kind, declared, orphans};
use super::spec::{Lock, PENDING_D1, Spec};
use serde_json::json;
use std::collections::BTreeSet;

const DEV: &str = include_str!("../../../infra/envs/dev.json");
const DEV_LOCK: &str = include_str!("../../../infra/envs/dev.lock.json");
const PROD: &str = include_str!("../../../infra/envs/prod.json");
const PROD_LOCK: &str = include_str!("../../../infra/envs/prod.lock.json");

fn workers(spec: &str, lock: &str) -> (Spec, Vec<Deployable>) {
    let spec = Spec::parse(spec).unwrap();
    let lock: Lock = serde_json::from_str(lock).unwrap();
    let workers = inventory::deployables(&spec, &lock).unwrap();
    (spec, workers)
}
fn prod() -> (Spec, Vec<Deployable>) {
    workers(PROD, PROD_LOCK)
}
fn dev() -> (Spec, Vec<Deployable>) {
    workers(DEV, DEV_LOCK)
}
fn role<'a>(workers: &'a [Deployable], role: &str) -> &'a Deployable {
    workers.iter().find(|w| w.role == role).unwrap()
}
fn hosts_of(worker: &Deployable) -> Vec<(String, bool)> {
    inventory::routes(&worker.config)
        .into_iter()
        .map(|r| (r.pattern, r.custom_domain))
        .collect()
}
fn every_declared() -> BTreeSet<(Kind, String)> {
    let mut all = declared(&prod().1);
    all.extend(declared(&dev().1));
    all
}

#[test]
fn prod_runs_the_dev_layout_on_the_production_hosts() {
    let (spec, workers) = prod();
    assert_eq!(spec.prefix, "yonedarepo-prod");
    assert_eq!(spec.git_ref.as_deref(), Some("main"));
    assert_eq!(spec.secrets_file, "~/.config/yonedarepo/prod.env");
    let host = |p: &str, domain: bool| (p.to_owned(), domain);
    assert_eq!(
        hosts_of(role(&workers, "platform")),
        [
            host("api.yonedarepo.com", true),
            host("https://api.yonedarepo.com/*", false)
        ]
    );
    assert_eq!(
        hosts_of(role(&workers, "agents")),
        [
            host("yonedarepo.com", true),
            host("www.yonedarepo.com", true),
            host("https://www.yonedarepo.com/*", false)
        ]
    );
    assert!(
        !workers.iter().any(|w| w.role == "sites"),
        "website previews left with the agent layer"
    );
    assert!(hosts_of(role(&workers, "superfan")).is_empty());
    assert!(
        !workers.iter().any(|w| w.role == "bench"),
        "no bench in prod"
    );
    assert!(
        !workers.iter().any(|w| w.role.starts_with("region-")),
        "no regional client in prod"
    );

    let platform = &role(&workers, "platform").config;
    assert_eq!(platform["vars"]["LAND_MODE"], "batch");
    assert!(
        platform["vars"].get("REGION_HINT_TEST").is_none(),
        "location hints are a dev test"
    );
    assert_eq!(platform["vars"]["WEB_ORIGIN"], "https://yonedarepo.com");
    assert_eq!(platform["ratelimits"][0]["namespace_id"], "1001");
    assert!(
        platform.get("placement").is_none(),
        "the public API entry stays global"
    );
    assert_eq!(platform["vars"]["TRAFFIC_EVENTS"], "on");
    assert_eq!(platform["vars"]["TRAFFIC_REPORT"], "on");
    assert_eq!(platform["vars"]["REGION_SIGNALS"], "on");
    assert_eq!(
        platform["analytics_engine_datasets"],
        json!([{"binding": "SITE_EVENTS", "dataset": "yonedarepo_prod_site_events"}])
    );
    assert_eq!(
        platform["secrets_store_secrets"],
        json!([
            {"binding": "REVIEW_MODEL_KEY", "store_id": "3d9115d4fe864c54a792bcb790a763e3", "secret_name": "ZAI"},
            {"binding": "RESEND_API_KEY", "store_id": "3d9115d4fe864c54a792bcb790a763e3", "secret_name": "Resend-Yoneda"}
        ])
    );
    let check = &platform["containers"][0];
    assert_eq!(check["class_name"], "CheckContainer");
    assert_eq!(check["max_instances"], 4);
    assert_eq!(check["constraints"]["regions"], json!(["ENAM"]));

    let agents = &role(&workers, "agents").config;
    let vars = &agents["vars"];
    assert_eq!(vars["PUBLIC_APP_ORIGIN"], "https://yonedarepo.com");
    // The Web Analytics site token is public (it ships in the page); prod has its own site.
    let beacon = vars["WEB_ANALYTICS_TOKEN"].as_str().unwrap_or_default();
    assert!(beacon.len() == 32 && beacon.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(vars["SEO_INDEXING"], "on");
    // The operator list (the session's is_admin hint); filled per env by the lead.
    assert!(vars["ADMIN_ACCOUNTS"].is_string());
    // Sign-ins run here too, so the switch is set with the platform Worker's.
    assert_eq!(vars["AUDIT_LOG"], "off");
    // The ping and platform client counts: dev measures them first (docs/load-testing.md).
    assert_eq!(vars["TRAFFIC_EVENTS"], "on");
    // Internal accounts leave the ping too, so it is set with the platform Worker's.
    assert_eq!(vars["TRAFFIC_REPORT"], "on");
    // Sign-ups and repository requests share the approved locality behavior.
    assert_eq!(vars["REGION_SIGNALS"], "on");
    // The accepted observability wave includes request and browser diagnostics.
    assert_eq!(vars["REQUEST_IDS"], "on");
    assert_eq!(vars["CLIENT_ERRORS"], "on");
    assert_eq!(vars["CLIENT_PERFORMANCE"], "on");
    assert_eq!(vars["OPERATION_METRICS"], "on");
    assert_eq!(vars["OPERATION_COMPONENT"], "front");
    assert_eq!(vars["OPERATION_DETAIL_EVERY"], "10");
    assert_eq!(vars["SIGNUP_PROTECTION"], "on");
    assert_eq!(
        vars["TURNSTILE_HOSTNAMES"],
        "yonedarepo.com,www.yonedarepo.com"
    );
    assert!(
        vars["TURNSTILE_SITE_KEY"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    for switch in [
        "CELLS",
        "AUTOMATIC_LOCALITY",
        "GLOBAL_AUTH_LIMITS",
        "STATIC_ASSET_CACHE",
        "FAST_APP_HEAD",
        "OVERVIEW_MARKDOWN_PRELOAD",
        "EARLY_READS",
        "REGIONAL_API",
        "RESPONSE_LATENCY",
    ] {
        assert_eq!(vars[switch], "on", "{switch}");
    }
    assert_eq!(vars.as_object().map(|v| v.len()), Some(26));
    assert_eq!(
        role(&workers, "superfan").config["vars"]["RESPONSE_LATENCY"],
        "on"
    );
    let (_, dev_workers) = dev();
    for name in ["agents", "superfan"] {
        assert_eq!(
            role(&dev_workers, name).config["vars"]["RESPONSE_LATENCY"],
            "on"
        );
    }
    assert!(
        agents.get("placement").is_none(),
        "frontend runs at the edge"
    );
    assert_eq!(
        agents["analytics_engine_datasets"],
        json!([{"binding": "SITE_EVENTS", "dataset": "yonedarepo_prod_site_events"}])
    );
    for absent in [
        "secrets_store_secrets",
        "containers",
        "queues",
        "d1_databases",
    ] {
        assert!(
            agents.get(absent).is_none(),
            "the front Worker has no {absent}"
        );
    }
    // Its one store: the public downloads (CLI releases, the Claude Code marketplace),
    // which it only reads.
    assert_eq!(
        agents["r2_buckets"],
        json!([{"binding": "DOWNLOADS", "bucket_name": "yonedarepo-prod-downloads"}])
    );
    assert_eq!(agents["ratelimits"][0]["namespace_id"], "1001");
    assert_eq!(
        role(&workers, "agents").health,
        Some(("https://yonedarepo.com".into(), "yonedarepo".into()))
    );
    assert_eq!(
        role(&workers, "platform").health,
        Some((
            "https://api.yonedarepo.com".into(),
            "yonedarepo-platform".into()
        ))
    );
}

#[test]
fn prod_retired_names_are_exact_and_never_match_a_declared_name() {
    let (spec, _) = prod();
    let retired = &spec.retired;
    assert_eq!(
        retired.prefix, None,
        "the dev env takes over yonedarepo-dev-*"
    );
    for (kind, name) in [
        (Kind::Worker, "yonedarepo-dev"),
        (Kind::Worker, "yonedarepo-apps-dev"),
        (Kind::Worker, "yonedarepo-sites-dev"),
        (Kind::Container, "yonedarepo-dev-executioncontainer"),
        (Kind::Queue, "yoneda-dev-agent"),
        (Kind::Queue, "yoneda-dev-dead-letter"),
        (Kind::D1, "yonedarepo-dev-index"),
        (Kind::R2, "yonedarepo-dev-objects"),
        (Kind::Artifacts, "yoneda-dev"),
    ] {
        assert!(retired.matches(kind, name), "{name}");
    }
    // The dev env after its rename, and kinds other than the listed one.
    for (kind, name) in [
        (Kind::Worker, "yonedarepo-dev-platform"),
        (Kind::Worker, "yonedarepo-dev-agents"),
        (Kind::Container, "yonedarepo-dev-platform-checkcontainer"),
        (Kind::Queue, "yonedarepo-dev-platform-jobs"),
        (Kind::D1, "yonedarepo-dev-platform-index"),
        (Kind::R2, "yonedarepo-dev-agents-objects"),
        (Kind::Workflow, "yonedarepo-dev-platform-import"),
        (Kind::Artifacts, "yonedarepo-dev"),
        (Kind::R2, "yonedarepo-dev"),
    ] {
        assert!(!retired.matches(kind, name), "{name} must stay");
    }
    for (kind, name) in every_declared() {
        assert!(
            !retired.matches(kind, &name),
            "prod retires a declared {name}"
        );
        assert!(
            !dev().0.retired.matches(kind, &name),
            "dev retires a declared {name}"
        );
    }
}

#[test]
fn dev_retires_its_staging_prefix_only() {
    let retired = dev().0.retired;
    assert_eq!(retired.prefix.as_deref(), Some("yonedarepo-staging"));
    for name in [
        "yonedarepo-staging",
        "yonedarepo-staging-platform",
        "yonedarepo-staging-agents-dead-letter",
    ] {
        assert!(retired.matches(Kind::Queue, name), "{name}");
    }
    for name in [
        "yonedarepo-stagingx",
        "yonedarepo-dev-platform",
        "yonedarepo-dev",
        "yonedarepo-staging2-a",
    ] {
        assert!(!retired.matches(Kind::Worker, name), "{name}");
    }
}

#[test]
fn dev_retires_the_platform_dev_stack_by_exact_name() {
    let retired = dev().0.retired;
    for (kind, name) in [
        (Kind::Worker, "yonedarepo-platform-dev"),
        (Kind::Worker, "yonedarepo-agents-dev"),
        (Kind::Worker, "yonedarepo-superfan-dev"),
        (Kind::Worker, "yonedarepo-eval-dev"),
        (Kind::Container, "yonedarepo-platform-dev-checkcontainer"),
        (Kind::Container, "yonedarepo-agents-dev-agentsandbox"),
        (Kind::Queue, "yonedarepo-platform-dev-dead-letter"),
        (Kind::Queue, "yonedarepo-agents-dev-agent"),
        (Kind::Workflow, "yonedarepo-platform-dev-import"),
        (Kind::D1, "yonedarepo-agents-dev-index"),
        (Kind::R2, "yonedarepo-platform-dev-analytics"),
        (Kind::Artifacts, "yoneda-platform-dev"),
        (Kind::Worker, "yonedarepo-acceptance"),
        (Kind::Worker, "yonedarepo-acceptance-sites"),
        (Kind::Worker, "yonedarepo-bench-client"),
        (Kind::Container, "yonedarepo-acceptance-executioncontainer"),
        (Kind::Queue, "yonedarepo-acceptance-publish"),
        (Kind::D1, "yonedarepo-acceptance-index"),
        (Kind::R2, "yonedarepo-acceptance-objects"),
    ] {
        assert!(retired.matches(kind, name), "{name}");
    }
    for (kind, name) in [
        (Kind::Worker, "yonedarepo-platform-dev-x"),
        (Kind::Worker, "yonedarepo-eval"),
        (Kind::Queue, "yonedarepo-platform-dev"),
    ] {
        assert!(
            !retired.matches(kind, name),
            "{name} is not an exact retired name"
        );
    }
}

#[test]
fn dev_and_prod_never_share_a_rate_limit_namespace() {
    let namespaces = |workers: &[Deployable]| -> BTreeSet<String> {
        workers
            .iter()
            .flat_map(|w| {
                w.config["ratelimits"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .filter_map(|r| r["namespace_id"].as_str().map(str::to_owned))
            .collect()
    };
    let (dev_namespaces, prod_namespaces) = (namespaces(&dev().1), namespaces(&prod().1));
    let prod_ids = ["1001", "1002", "1003", "1004"].map(str::to_owned);
    assert_eq!(prod_namespaces, BTreeSet::from(prod_ids));
    let dev_ids = ["2001", "2002", "2003", "2004"].map(str::to_owned);
    assert_eq!(dev_namespaces, BTreeSet::from(dev_ids));
    assert!(dev_namespaces.is_disjoint(&prod_namespaces));
    for (_, workers) in [dev(), prod()] {
        let ids = |name| {
            role(&workers, name).config["ratelimits"]
                .as_array()
                .unwrap()
                .iter()
                .map(|limit| limit["namespace_id"].as_str().unwrap().to_owned())
                .collect::<BTreeSet<_>>()
        };
        assert!(ids("platform").is_disjoint(&ids("platform-weur")));
        assert!(ids("agents").is_subset(&ids("platform")));
    }
}

#[test]
fn read_performance_switches_have_dev_prod_parity() {
    for (_, workers) in [dev(), prod()] {
        assert_eq!(role(&workers, "agents").config["vars"]["EARLY_READS"], "on");
        assert_eq!(
            role(&workers, "agents").config["vars"]["OVERVIEW_MARKDOWN_PRELOAD"],
            "on"
        );
        for name in ["platform", "platform-weur"] {
            for flag in [
                "SHARED_READ_TREES",
                "EDGE_FIRST_READS",
                "JOINED_REPO_PATH",
                "OVERVIEW_BOOTSTRAP",
                "OVERVIEW_DEFER_ACTIVITY",
                "REPO_IMAGE_REVALIDATION",
                "RECENT_VERSIONS",
            ] {
                assert_eq!(
                    role(&workers, name).config["vars"][flag],
                    "on",
                    "{name} must inherit the same {flag} configuration"
                );
            }
        }
    }
}

#[test]
fn dev_is_renamed_on_the_same_hosts_and_secrets() {
    let (spec, workers) = dev();
    assert_eq!(spec.prefix, "yonedarepo-dev");
    assert_eq!(spec.secrets_file, "~/.config/yonedarepo/staging.env");
    assert_eq!(
        spec.worker_names().unwrap(),
        [
            "yonedarepo-dev-superfan",
            "yonedarepo-dev-platform",
            "yonedarepo-dev-platform-weur",
            "yonedarepo-dev-api-enam",
            "yonedarepo-dev-api-weur",
            "yonedarepo-dev-api-apac",
            "yonedarepo-dev-api-oc",
            "yonedarepo-dev-api-sam",
            "yonedarepo-dev-api-afr",
            "yonedarepo-dev-edge",
            "yonedarepo-dev-agents-managed",
            "yonedarepo-dev-agents",
            "yonedarepo-dev-bench",
            "yonedarepo-dev-bench2",
            "yonedarepo-dev-region-na",
            "yonedarepo-dev-region-eu",
            "yonedarepo-dev-region-ap",
            "yonedarepo-dev-region-sa",
            "yonedarepo-dev-deadman"
        ]
    );
    let hosts: Vec<Vec<(String, bool)>> = workers.iter().map(hosts_of).collect();
    let host = |p: &str, domain: bool| (p.to_owned(), domain);
    assert_eq!(
        hosts,
        [
            vec![],
            vec![
                host("api.dev.yonedarepo.com", true),
                host("https://api.dev.yonedarepo.com/*", false)
            ],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![host("edge.dev.yonedarepo.com", true)],
            vec![host("managed.dev.yonedarepo.com", true)],
            vec![
                host("dev.yonedarepo.com", true),
                host("https://dev.yonedarepo.com/*", false)
            ],
            vec![host("hook-receiver.yonedaai.org", true)],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![],
        ]
    );
    let agents = &role(&workers, "agents").config;
    assert_eq!(agents["ratelimits"][0]["namespace_id"], "2001");
    let mut strings = Vec::new();
    collect(
        &workers.iter().map(|w| w.config.clone()).collect::<Vec<_>>(),
        &mut strings,
    );
    assert!(
        !strings
            .iter()
            .any(|s| s.contains("staging-") && !s.contains("staging.env")),
        "no staging name is left in the dev configs"
    );
}

fn collect(values: &[serde_json::Value], out: &mut Vec<String>) {
    for value in values {
        match value {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Array(items) => collect(items, out),
            serde_json::Value::Object(map) => {
                collect(&map.values().cloned().collect::<Vec<_>>(), out)
            }
            _ => {}
        }
    }
}

#[test]
fn dev_orphans_are_staging_and_platform_dev_never_old_prod_or_new_dev() {
    let (spec, workers) = dev();
    let mut live = cutover_account();
    for name in ["yonedarepo-staging-platform", "yonedarepo-staging-agents"] {
        live.workers.insert(name.into(), Default::default());
    }
    live.containers.insert(
        "yonedarepo-staging-platform-checkcontainer".into(),
        json!({"id": "app-staging"}),
    );
    live.d1
        .insert("yonedarepo-staging-platform-index".into(), "2aca".into());
    live.artifacts
        .insert("yonedarepo-staging".into(), vec!["repo-1".into()]);
    let rows = orphans(&spec.retired, &every_declared(), &live);
    let found: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        found,
        [
            "yonedarepo-platform-dev",
            "yonedarepo-staging-agents",
            "yonedarepo-staging-platform",
            "yonedarepo-staging-platform-checkcontainer",
            "yonedarepo-staging-platform-index",
            "yonedarepo-staging",
        ]
    );
    // Host moves of the rename: from the staging Workers to the new names.
    let mut hosts_live = Live::default();
    holding(
        &mut hosts_live,
        "dev.yonedarepo.com",
        "yonedarepo-staging-agents",
        true,
        "d1",
    );
    holding(
        &mut hosts_live,
        "https://dev.yonedarepo.com/*",
        "yonedarepo-staging-agents",
        false,
        "r1",
    );
    holding(
        &mut hosts_live,
        "hook-receiver.yonedaai.org",
        "yonedarepo-staging-bench",
        true,
        "d2",
    );
    let moved: Vec<String> = workers
        .iter()
        .flat_map(|w| hosts::plan(w, &hosts_live).unwrap())
        .map(|m| m.describe())
        .collect();
    assert_eq!(
        moved,
        [
            "domain dev.yonedarepo.com: yonedarepo-staging-agents -> yonedarepo-dev-agents",
            "route https://dev.yonedarepo.com/*: yonedarepo-staging-agents -> yonedarepo-dev-agents",
            "domain hook-receiver.yonedaai.org: yonedarepo-staging-bench -> yonedarepo-dev-bench",
        ]
    );
}

/// The account mid-cutover: old prod, the new prod Workers and dev under its new names.
fn cutover_account() -> Live {
    let mut live = Live::default();
    for name in [
        "yonedarepo-dev",
        "yonedarepo-apps-dev",
        "yonedarepo-sites-dev",
        "yonedarepo-prod-platform",
        "yonedarepo-dev-platform",
        "yonedarepo-platform-dev",
    ] {
        live.workers.insert(name.into(), Default::default());
    }
    live.containers.insert(
        "yonedarepo-dev-executioncontainer".into(),
        json!({"id": "app-old"}),
    );
    live.containers.insert(
        "yonedarepo-dev-platform-checkcontainer".into(),
        json!({"id": "app-dev"}),
    );
    for (queue, consumer) in [
        ("yoneda-dev-agent", "yonedarepo-dev"),
        ("yoneda-dev-dead-letter", ""),
        ("yonedarepo-dev-platform-jobs", "yonedarepo-dev-platform"),
    ] {
        let scripts = live.queues.entry(queue.into()).or_default();
        if !consumer.is_empty() {
            scripts.insert(consumer.into());
        }
    }
    live.d1.insert("yonedarepo-dev-index".into(), "182c".into());
    live.d1
        .insert("yonedarepo-dev-platform-index".into(), "aaaa".into());
    live.r2.insert("yonedarepo-dev-objects".into());
    live.r2.insert("yonedarepo-dev-platform-objects".into());
    live.workflows
        .insert("yonedarepo-dev-platform-import".into());
    live.artifacts
        .insert("yoneda-dev".into(), vec!["r1".into(), "r2".into()]);
    live
}

#[test]
fn orphans_are_exactly_the_old_prod_resources() {
    let (spec, _) = prod();
    let rows = orphans(&spec.retired, &every_declared(), &cutover_account());
    let found: Vec<(&str, &str)> = rows.iter().map(|r| (r.kind, r.name.as_str())).collect();
    assert_eq!(
        found,
        [
            ("worker", "yonedarepo-apps-dev"),
            ("worker", "yonedarepo-dev"),
            ("worker", "yonedarepo-sites-dev"),
            ("container", "yonedarepo-dev-executioncontainer"),
            ("queue", "yoneda-dev-agent"),
            ("queue", "yoneda-dev-dead-letter"),
            ("d1", "yonedarepo-dev-index"),
            ("r2", "yonedarepo-dev-objects"),
            ("artifacts", "yoneda-dev"),
        ]
    );
    assert!(rows.iter().all(|r| r.action == Action::Orphan));
    let worker = rows.iter().find(|r| r.name == "yonedarepo-dev").unwrap();
    assert_eq!(worker.detail, "consumes yoneda-dev-agent");

    // An emptied Artifacts namespace is no longer an orphan.
    let mut emptied = cutover_account();
    emptied.artifacts.insert("yoneda-dev".into(), vec![]);
    let rows = orphans(&spec.retired, &every_declared(), &emptied);
    assert!(!rows.iter().any(|r| r.kind == "artifacts"));
}

#[test]
fn prune_deletes_in_dependency_order_and_refuses_bound_or_unread_rows() {
    let (spec, _) = prod();
    let live = cutover_account();
    let protected = every_declared();
    let rows = orphans(&spec.retired, &protected, &live);
    assert_eq!(refusal(&rows, &protected, &live), None);
    let steps: Vec<String> = deletions(&rows, &live)
        .into_iter()
        .map(|(_, args)| args.join(" "))
        .collect();
    assert_eq!(
        steps,
        [
            "queues consumer remove yoneda-dev-agent yonedarepo-dev",
            "delete yonedarepo-apps-dev --force",
            "delete yonedarepo-dev --force",
            "delete yonedarepo-sites-dev --force",
            "containers delete app-old",
            "artifacts repos delete r1 --namespace yoneda-dev --force",
            "artifacts repos delete r2 --namespace yoneda-dev --force",
            "queues delete yoneda-dev-agent",
            "queues delete yoneda-dev-dead-letter",
            "d1 delete yonedarepo-dev-index --skip-confirmation",
            "r2 bucket delete yonedarepo-dev-objects",
        ]
    );
    assert!(
        !steps.iter().any(|s| s.contains("yonedarepo-dev-platform")
            || s.contains("yonedarepo-prod")
            || s.contains("yonedarepo-platform-dev")),
        "{steps:?}"
    );

    // A retired name that a current spec binds is never deleted.
    let mut bound = protected.clone();
    bound.insert((Kind::R2, "yonedarepo-dev-objects".into()));
    let rows = orphans(&spec.retired, &bound, &live);
    let row = rows
        .iter()
        .find(|r| r.name == "yonedarepo-dev-objects")
        .unwrap();
    assert_eq!(row.action, Action::Drift);
    let reason = refusal(&rows, &bound, &live).unwrap();
    assert!(reason.contains("r2 yonedarepo-dev-objects"), "{reason}");

    let mut unread = live.clone();
    unread.errors.push("Queues: HTTP 403".into());
    let rows = orphans(&spec.retired, &protected, &unread);
    assert!(
        refusal(&rows, &protected, &unread)
            .unwrap()
            .contains("cannot read")
    );
}

#[test]
fn prune_failures_count_only_while_the_resource_is_still_live() {
    // `wrangler delete` exits 1 after deleting a Worker when its token cannot list KV
    // namespaces; the re-read plan is the truth.
    let (spec, _) = prod();
    let live = cutover_account();
    let after = orphans(&spec.retired, &every_declared(), &live)
        .into_iter()
        .filter(|r| r.name == "yonedarepo-dev-objects")
        .collect::<Vec<_>>();
    let failed = vec![
        (
            "Worker yonedarepo-dev".to_owned(),
            "exit status: 1".to_owned(),
        ),
        (
            "R2 yonedarepo-dev-objects (must be empty)".to_owned(),
            "exit status: 1".to_owned(),
        ),
    ];
    assert_eq!(
        unresolved(failed, &after),
        ["R2 yonedarepo-dev-objects (must be empty): exit status: 1"]
    );
}

fn holding(live: &mut Live, host: &str, holder: &str, domain: bool, id: &str) {
    let (holders, ids) = if domain {
        (&mut live.domains, &mut live.domain_ids)
    } else {
        (&mut live.routes, &mut live.route_ids)
    };
    holders.insert(host.into(), holder.into());
    ids.insert(host.into(), id.into());
}

#[test]
fn hosts_held_by_old_workers_are_moved_and_own_hosts_are_left_alone() {
    let (_, workers) = prod();
    let mut live = Live::default();
    holding(
        &mut live,
        "yonedarepo.com",
        "yonedarepo-dev",
        true,
        "d-apex",
    );
    holding(
        &mut live,
        "www.yonedarepo.com",
        "yonedarepo-dev",
        true,
        "d-www",
    );
    holding(
        &mut live,
        "https://www.yonedarepo.com/*",
        "yonedarepo-dev",
        false,
        "r-www",
    );
    holding(
        &mut live,
        "api.yonedarepo.com",
        "yonedarepo-prod-platform",
        true,
        "d-api",
    );
    holding(
        &mut live,
        "https://dev.yonedarepo.com/*",
        "yonedarepo-staging-agents",
        false,
        "r-dev",
    );

    let moves = |role_name: &str| -> Vec<String> {
        hosts::plan(role(&workers, role_name), &live)
            .unwrap()
            .iter()
            .map(|m| format!("{} {}", m.describe(), m.id))
            .collect()
    };
    assert_eq!(
        moves("agents"),
        [
            "domain yonedarepo.com: yonedarepo-dev -> yonedarepo-prod-agents d-apex",
            "domain www.yonedarepo.com: yonedarepo-dev -> yonedarepo-prod-agents d-www",
            "route https://www.yonedarepo.com/*: yonedarepo-dev -> yonedarepo-prod-agents r-www",
        ]
    );
    assert_eq!(
        moves("platform"),
        Vec::<String>::new(),
        "api is already held by the new platform; its unheld route is simply attached"
    );
    assert!(moves("superfan").is_empty());

    let mut no_id = live.clone();
    no_id.domain_ids.remove("yonedarepo.com");
    assert!(hosts::plan(role(&workers, "agents"), &no_id).is_err());
    let mut unread = live.clone();
    unread.errors.push("Routes: HTTP 403".into());
    assert!(hosts::plan(role(&workers, "agents"), &unread).is_err());
}

#[test]
fn pending_d1_entries_generate_but_count_as_not_created() {
    // A new regional database is pending while the existing identities stay recorded.
    let database = "yonedarepo-prod-platform-index-weur";
    let mut pending: serde_json::Value = serde_json::from_str(PROD_LOCK).unwrap();
    pending["d1"][database] = json!(PENDING_D1);
    let (spec, workers) = workers(PROD, &pending.to_string());
    let lock: Lock = serde_json::from_value(pending).unwrap();
    for worker in [role(&workers, "platform"), role(&workers, "platform-weur")] {
        let binding = worker.config["d1_databases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|binding| binding["database_name"] == database)
            .unwrap();
        assert_eq!(binding["database_id"], PENDING_D1);
    }
    let mut live = Live::default();
    live.d1.insert(database.into(), "real-id".into());
    let effective = effective_lock(&spec, &lock, &live).unwrap();
    let mut expected = lock.d1.clone();
    expected.insert(database.into(), "real-id".into());
    assert_eq!(
        effective.d1, expected,
        "existing identities must stay unchanged"
    );
    let error = crate::deploy_guard::refuse_pending(&super::spec::Env::Prod, &lock)
        .unwrap_err()
        .to_string();
    assert!(error.contains(database), "{error}");
    assert!(
        error.contains("infra prepare --env prod --confirm"),
        "{error}"
    );
    crate::deploy_guard::refuse_pending(&super::spec::Env::Prod, &effective).unwrap();
}

#[test]
fn declared_names_cover_bindings_and_resources() {
    let (_, workers) = prod();
    let names = declared(&workers);
    for (kind, name) in [
        (Kind::Worker, "yonedarepo-prod-superfan"),
        (Kind::Container, "yonedarepo-prod-platform-checkcontainer"),
        (Kind::Workflow, "yonedarepo-prod-platform-import"),
        (Kind::Queue, "yonedarepo-prod-platform-dead-letter"),
        (Kind::D1, "yonedarepo-prod-platform-index"),
        (Kind::R2, "yonedarepo-prod-platform-objects"),
    ] {
        assert!(names.contains(&(kind, name.to_owned())), "{name}");
    }
}

#[test]
fn an_empty_2xx_answer_counts_as_success() {
    use reqwest::StatusCode;
    use serde_json::json;
    let ok = super::live::succeeded;
    // DELETE /workers/domains/:id answers 200 with no body.
    assert!(ok(StatusCode::OK, &serde_json::Value::Null));
    assert!(ok(StatusCode::OK, &json!({"success": true})));
    assert!(!ok(StatusCode::OK, &json!({"success": false})));
    assert!(!ok(StatusCode::NOT_FOUND, &serde_json::Value::Null));
    assert!(!ok(StatusCode::FORBIDDEN, &json!({"success": true})));
}

#[test]
fn search_code_memo_has_dev_prod_and_cell_parity() {
    for (_, workers) in [dev(), prod()] {
        for worker in workers.iter().filter(|w| w.role.starts_with("platform")) {
            assert_eq!(worker.config["vars"]["SEARCH_CODE_MEMO"], "on");
        }
    }
}

#[test]
fn overview_admitted_snapshot_has_dev_prod_and_cell_parity() {
    for ((_, workers), expected) in [(dev(), "on"), (prod(), "on")] {
        for worker in workers
            .iter()
            .filter(|w| w.role.starts_with("platform") || w.role.starts_with("api-"))
        {
            assert_eq!(
                worker.config["vars"]["OVERVIEW_ADMITTED_SNAPSHOT"],
                expected
            );
        }
    }
}

#[test]
fn managed_list_speed_switch_has_dev_prod_parity() {
    for (_, workers) in [dev(), prod()] {
        assert_eq!(
            role(&workers, "agents-managed").config["vars"]["FAST_AGENTS_LIST"],
            "on"
        );
    }
}

#[test]
fn api_alias_and_authority_placement_leave_public_entries_global() {
    for (_, workers) in [dev(), prod()] {
        for (name, region) in [
            ("api-enam", "aws:us-east-1"),
            ("platform-weur", "aws:eu-central-1"),
        ] {
            assert_eq!(
                role(&workers, name).config["placement"],
                json!({"mode":"targeted", "region":region})
            );
        }
        let front = &role(&workers, "agents").config;
        assert!(front.get("placement").is_none());
        for binding in front["services"].as_array().unwrap() {
            let name = binding["binding"].as_str().unwrap();
            if name == "PLATFORM" || name.starts_with("CELL_") {
                assert!(
                    binding.get("entrypoint").is_none(),
                    "placement must reach default fetch"
                );
            }
        }
    }
}

#[test]
fn repository_usage_is_enabled_for_each_api_and_authority_in_both_environments() {
    for (_, workers) in [dev(), prod()] {
        for worker in workers
            .iter()
            .filter(|w| w.role.starts_with("platform") || w.role.starts_with("api-"))
        {
            assert_eq!(
                worker.config["vars"]["REPO_ANALYTICS"], "on",
                "{}",
                worker.role
            );
            assert_eq!(worker.config["vars"]["TRAFFIC_EVENTS"], "on");
            assert_eq!(worker.config["vars"]["TRAFFIC_REPORT"], "on");
            assert!(
                worker.config["analytics_engine_datasets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|d| d["binding"] == "SITE_EVENTS")
            );
        }
    }
}
