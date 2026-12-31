use super::*;
use crate::Dialog;
use scoop_engine::Inventory;
use std::rc::Rc;

/// Failed installs invalidate the engine's remembered offer. Re-resolve the
/// same ID without changing manager, global prefix, registry or version, and
/// let the normal review check the newly returned details.
impl Pilot {
    pub(crate) fn retry_task(&mut self, request: Request, w: &mut Window, cx: &mut Context<Self>) {
        let manager = request.manager;
        if !self.request_context_matches(&request) {
            return self.changed_target(cx);
        }
        self.set_query("", w, cx);
        w.focus(&self.focus, cx);
        let Action::Install { id } = &request.action else {
            self.submit(vec![request], cx);
            return;
        };
        if manager.uses_catalog() {
            self.submit(vec![request], cx);
            return;
        }
        let id = id.clone();
        if self.demo {
            let results = self.preview.search(manager, &id);
            self.retry_offer(request, results, cx);
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let ticket = Rc::new(());
        self.dialog = Some(Dialog::Text {
            heading: format!("{}  ·  {id}", manager.name()),
            text: self
                .t(
                    "正在核对软件包和安装位置…",
                    "Checking package and location…",
                )
                .into(),
            loading: Some(ticket.clone()),
        });
        let key = request.instance.clone();
        let generation = self.generations.get(&manager).copied();
        Self::worker(
            cx,
            move || engine.search(manager, &id, key.as_deref()),
            move |this, result, cx| {
                if !matches!(&this.dialog, Some(Dialog::Text { loading: Some(current), .. }) if Rc::ptr_eq(current, &ticket))
                {
                    return;
                }
                this.dialog = None;
                if this.generations.get(&manager).copied() != generation {
                    return this.changed_target(cx);
                }
                match result {
                    Ok(hits) => this.retry_offer(request, hits, cx),
                    Err(message) => this.notify(message, cx),
                }
            },
        );
        cx.notify();
    }

    fn retry_offer(&mut self, request: Request, mut results: Inventory, cx: &mut Context<Self>) {
        let Some(id) = request.action.package_id() else {
            return;
        };
        results.packages.retain(|r| r.id == id);
        if !self.request_context_matches(&request)
            || !matches!(results.packages.as_slice(), [r] if !r.multiple && request.target_version.as_ref().is_none_or(|v| v == &r.version))
        {
            return self.changed_target(cx);
        }
        self.online.results.insert(request.manager, results);
        self.reindex(cx);
        self.submit(vec![request], cx);
    }
}
