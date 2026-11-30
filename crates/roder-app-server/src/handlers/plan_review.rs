use roder_api::events::RoderEvent;
use roder_api::plan_review::{PlanComment, PlanReview, PlanReviewStatus, PlanRewrite};
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, not_found};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("plan/review/read", |s, p| {
            Box::pin(s.handle_plan_review_read(p))
        })
        .typed("plan/review/comment", |s, p| {
            Box::pin(s.handle_plan_review_comment(p))
        })
        .typed("plan/review/rewrite", |s, p| {
            Box::pin(s.handle_plan_review_rewrite(p))
        })
        .typed("plan/review/approve", |s, p| {
            Box::pin(s.handle_plan_review_approve(p))
        })
        .typed("plan/review/reject", |s, p| {
            Box::pin(s.handle_plan_review_reject(p))
        });
}

impl AppServer {
    async fn handle_plan_review_read(
        &self,
        params: PlanReviewReadParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let review = self
            .find_plan_review(&params.thread_id, &params.review_id)
            .await?;
        Ok(serde_json::to_value(PlanReviewReadResult { review }).unwrap())
    }

    async fn handle_plan_review_comment(
        &self,
        params: PlanReviewCommentParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let Some(review) = self
            .find_plan_review(&params.thread_id, &params.review_id)
            .await?
        else {
            return Err(not_found(format!(
                "unknown plan review {:?}",
                params.review_id
            )));
        };
        let turn_id = review.turn_id.clone();
        let comment = PlanComment {
            id: uuid::Uuid::new_v4().to_string(),
            review_id: params.review_id,
            anchor: params.anchor,
            body: params.body,
            created_at: time::OffsetDateTime::now_utc(),
        };
        self.runtime
            .emit(RoderEvent::PlanReviewCommentAdded(
                roder_api::events::PlanReviewCommentAdded {
                    thread_id: params.thread_id.clone(),
                    turn_id: turn_id.clone(),
                    review_id: comment.review_id.clone(),
                    comment: comment.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        let _ = self
            .runtime
            .steer_turn(
                params.thread_id.clone(),
                turn_id,
                format!("Plan review comment: {}", comment.body),
                Vec::new(),
            )
            .await;
        Ok(serde_json::to_value(PlanReviewCommentResult { comment }).unwrap())
    }

    async fn handle_plan_review_rewrite(
        &self,
        params: PlanReviewRewriteParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let Some(review) = self
            .find_plan_review(&params.thread_id, &params.review_id)
            .await?
        else {
            return Err(not_found(format!(
                "unknown plan review {:?}",
                params.review_id
            )));
        };
        let turn_id = review.turn_id.clone();
        let rewrite = PlanRewrite {
            id: uuid::Uuid::new_v4().to_string(),
            review_id: params.review_id,
            replacement_markdown: params.replacement_markdown,
            created_at: time::OffsetDateTime::now_utc(),
        };
        self.runtime
            .emit(RoderEvent::PlanReviewRewritten(
                roder_api::events::PlanReviewRewritten {
                    thread_id: params.thread_id.clone(),
                    turn_id: turn_id.clone(),
                    review_id: rewrite.review_id.clone(),
                    rewrite: rewrite.clone(),
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        let _ = self
            .runtime
            .steer_turn(
                params.thread_id.clone(),
                turn_id,
                format!("Plan rewrite requested:\n{}", rewrite.replacement_markdown),
                Vec::new(),
            )
            .await;
        Ok(serde_json::to_value(PlanReviewRewriteResult { rewrite }).unwrap())
    }

    async fn handle_plan_review_approve(
        &self,
        params: PlanReviewApproveParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let Some(review) = self
            .find_plan_review(&params.thread_id, &params.review_id)
            .await?
        else {
            return Err(not_found(format!(
                "unknown plan review {:?}",
                params.review_id
            )));
        };
        self.runtime
            .emit(RoderEvent::PlanReviewApproved(
                roder_api::events::PlanReviewApproved {
                    thread_id: params.thread_id,
                    turn_id: review.turn_id,
                    review_id: params.review_id,
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(PlanReviewApproveResult { approved: true }).unwrap())
    }

    async fn handle_plan_review_reject(
        &self,
        params: PlanReviewRejectParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let Some(review) = self
            .find_plan_review(&params.thread_id, &params.review_id)
            .await?
        else {
            return Err(not_found(format!(
                "unknown plan review {:?}",
                params.review_id
            )));
        };
        self.runtime
            .emit(RoderEvent::PlanReviewRejected(
                roder_api::events::PlanReviewRejected {
                    thread_id: params.thread_id,
                    turn_id: review.turn_id,
                    review_id: params.review_id,
                    reason: params.reason,
                    timestamp: time::OffsetDateTime::now_utc(),
                },
            ))
            .await;
        Ok(serde_json::to_value(PlanReviewRejectResult { rejected: true }).unwrap())
    }

    async fn find_plan_review(
        &self,
        thread_id: &String,
        review_id: &str,
    ) -> Result<Option<PlanReview>, JsonRpcError> {
        let snapshot = self
            .runtime
            .load_thread(thread_id)
            .await
            .map_err(internal_error)?;
        let Some(snapshot) = snapshot else {
            return Ok(None);
        };
        let mut review = None;
        for envelope in snapshot.events {
            match envelope.event {
                RoderEvent::PlanReviewCreated(event) if event.review.id == review_id => {
                    review = Some(event.review);
                }
                RoderEvent::PlanReviewStatusChanged(event) if event.review_id == review_id => {
                    if let Some(review) = review.as_mut() {
                        review.status = event.status;
                        review.updated_at = event.timestamp;
                    }
                }
                RoderEvent::PlanReviewCommentAdded(event) if event.review_id == review_id => {
                    if let Some(review) = review.as_mut() {
                        review.comments.push(event.comment);
                        review.updated_at = event.timestamp;
                    }
                }
                RoderEvent::PlanReviewRewritten(event) if event.review_id == review_id => {
                    if let Some(review) = review.as_mut() {
                        review.status = PlanReviewStatus::Rewritten;
                        review.markdown = event.rewrite.replacement_markdown.clone();
                        review.rewrites.push(event.rewrite);
                        review.updated_at = event.timestamp;
                    }
                }
                RoderEvent::PlanReviewApproved(event) if event.review_id == review_id => {
                    if let Some(review) = review.as_mut() {
                        review.status = PlanReviewStatus::Approved;
                        review.updated_at = event.timestamp;
                    }
                }
                RoderEvent::PlanReviewRejected(event) if event.review_id == review_id => {
                    if let Some(review) = review.as_mut() {
                        review.status = PlanReviewStatus::Rejected;
                        review.updated_at = event.timestamp;
                    }
                }
                _ => {}
            }
        }
        Ok(review)
    }
}
