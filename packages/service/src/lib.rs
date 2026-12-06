pub mod badges;
mod invite;
pub mod invite_embed;
pub mod invite_emojis;
mod linked_roles;
pub mod roles;
pub mod sponsorship;
pub mod support;
mod support_scan;

use worker::{
    Context, Env, Request, Response, Result, Router, ScheduleContext, ScheduledEvent, event,
};

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _context: ScheduleContext) {
    support_scan::scan(&env).await;
    linked_roles::refresh(&env).await;
}

#[event(fetch)]
async fn fetch(request: Request, env: Env, _context: Context) -> Result<Response> {
    badges::routes(invite::routes(linked_roles::routes(Router::new())))
        .run(request, env)
        .await
}
