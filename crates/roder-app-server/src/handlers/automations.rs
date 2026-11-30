use crate::router::RpcRouter;

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .default_params("automations/list", |s, p| {
            Box::pin(s.handle_automations_list(p))
        })
        .typed("automations/create", |s, p| {
            Box::pin(s.handle_automations_create(p))
        })
        .typed("automations/update", |s, p| {
            Box::pin(s.handle_automations_update(p))
        })
        .typed("automations/delete", |s, p| {
            Box::pin(s.handle_automations_delete(p))
        })
        .typed("automations/runNow", |s, p| {
            Box::pin(s.handle_automations_run_now(p))
        })
        .typed("automations/runs", |s, p| {
            Box::pin(s.handle_automations_runs(p))
        })
        .typed("automations/cancelRun", |s, p| {
            Box::pin(s.handle_automations_cancel_run(p))
        })
        .no_params("automations/status", |s| {
            Box::pin(s.handle_automations_status())
        })
        .typed("eval/reports/list", |s, p| {
            Box::pin(
                async move { crate::evals::handle_eval_reports_list(&s.runtime.workspace(), p) },
            )
        })
        .typed("eval/report/read", |s, p| {
            Box::pin(
                async move { crate::evals::handle_eval_report_read(&s.runtime.workspace(), p) },
            )
        })
        .no_params("forks/providers/list", |s| {
            Box::pin(s.handle_forks_providers_list())
        })
        .typed("forks/list", |s, p| Box::pin(s.handle_forks_list(p)))
        .typed("forks/create", |s, p| Box::pin(s.handle_forks_create(p)))
        .typed("forks/remove", |s, p| Box::pin(s.handle_forks_remove(p)))
        .typed("stats/summary", |s, p| Box::pin(s.handle_stats_summary(p)))
        .typed("stats/tools", |s, p| Box::pin(s.handle_stats_tools(p)))
        .typed("stats/tokens", |s, p| Box::pin(s.handle_stats_tokens(p)))
        .typed("stats/sessions", |s, p| {
            Box::pin(s.handle_stats_sessions(p))
        })
        .typed("stats/backfill", |s, p| {
            Box::pin(s.handle_stats_backfill(p))
        })
        .typed("stats/export", |s, p| Box::pin(s.handle_stats_export(p)))
        .typed("knowledge/list", |s, p| {
            Box::pin(s.handle_knowledge_list(p))
        })
        .typed("knowledge/read", |s, p| {
            Box::pin(s.handle_knowledge_read(p))
        })
        .typed("knowledge/save", |s, p| {
            Box::pin(s.handle_knowledge_save(p))
        })
        .typed("knowledge/update", |s, p| {
            Box::pin(s.handle_knowledge_update(p))
        })
        .typed("knowledge/delete", |s, p| {
            Box::pin(s.handle_knowledge_delete(p))
        })
        .typed("knowledge/search", |s, p| {
            Box::pin(s.handle_knowledge_search(p))
        })
        .typed("knowledge/links/set", |s, p| {
            Box::pin(s.handle_knowledge_links_set(p))
        })
        .typed("knowledge/revisions/list", |s, p| {
            Box::pin(s.handle_knowledge_revisions_list(p))
        })
        .typed("index/status", |s, p| {
            Box::pin(s.handle_code_index_status(p))
        })
        .typed("index/rebuild", |s, p| {
            Box::pin(s.handle_code_index_rebuild(p))
        })
        .typed("index/search", |s, p| {
            Box::pin(s.handle_code_index_search(p))
        })
        .typed("index/readChunk", |s, p| {
            Box::pin(s.handle_code_index_read_chunk(p))
        })
        .typed("index/proofs/list", |s, p| {
            Box::pin(s.handle_code_index_proofs_list(p))
        })
        .typed("search_index/status", |s, p| {
            Box::pin(s.handle_search_index_status(p))
        })
        .typed("search_index/warmup", |s, p| {
            Box::pin(s.handle_search_index_warmup(p))
        })
        .typed("search_index/rebuild", |s, p| {
            Box::pin(s.handle_search_index_rebuild(p))
        })
        .typed("search_index/clear", |s, p| {
            Box::pin(s.handle_search_index_clear(p))
        })
        .typed("retrieval/recommendations", |s, p| {
            Box::pin(s.handle_retrieval_recommendations(p))
        })
        .typed("retrieval/metrics", |s, p| {
            Box::pin(s.handle_retrieval_metrics(p))
        })
        .typed("retrieval/promoted", |s, p| {
            Box::pin(s.handle_retrieval_promoted(p))
        });
}
