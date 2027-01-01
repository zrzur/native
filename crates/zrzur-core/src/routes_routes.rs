//! (lane routes) Routes the pages of lane "routes" need that `routes.rs`
//! does not have yet: Contact support (`ContactSupport.tsx`). Answers stay
//! `serde_json::Value`, read leniently like the web's `withoutNull`.

use serde_json::{Value, json};

use crate::api::{Api, Result, seg};

impl Api {
    /// `GET /support/tickets`: your tickets, newest first.
    pub async fn support_tickets(&self) -> Result<Value> {
        self.get("/support/tickets").await
    }

    /// `POST /support/tickets`: a new ticket (`category`, `subject`, `body`).
    pub async fn support_ticket_create(
        &self,
        category: &str,
        subject: &str,
        body: &str,
    ) -> Result<Value> {
        self.post(
            "/support/tickets",
            &json!({ "category": category, "subject": subject, "body": body }),
        )
        .await
    }

    /// `GET /support/tickets/:id`: one ticket with its talk.
    pub async fn support_ticket(&self, id: &str) -> Result<Value> {
        self.get(&format!("/support/tickets/{}", seg(id))).await
    }

    /// `POST /support/tickets/:id/messages`: a reply.
    pub async fn support_ticket_reply(&self, id: &str, body: &str) -> Result<Value> {
        self.post(
            &format!("/support/tickets/{}/messages", seg(id)),
            &json!({ "body": body }),
        )
        .await
    }

    /// `POST /support/tickets/:id/close` or `/reopen`.
    pub async fn support_ticket_state(&self, id: &str, reopen: bool) -> Result<Value> {
        let what = if reopen { "reopen" } else { "close" };
        self.post(&format!("/support/tickets/{}/{what}", seg(id)), &json!({}))
            .await
    }
}
