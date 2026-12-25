//! Replaceable previews and explicitly kept tables; relationships always append a preview.
use super::*;
#[derive(Clone)]
pub(super) struct TableTab {
    pub id: u64,
    pub browse: Browse,
    pub title: String,
    pub kept: bool,
    /// Pinned in the workspace tab strip; a pinned tab is also kept.
    pub tab_pinned: bool,
    /// Where the tab stands in the strip among tables and SQL editors alike: see
    /// `workspace_tabs::next_strip_place`. The tabs here are kept in that order.
    pub strip_place: u64,
    filters: Vec<db::filters::Filter>,
    originals: Vec<Option<db::filters::Filter>>,
    filters_visible: bool,
    snapshot: Option<Arc<TableSnapshot>>,
    view: View,
    selected: Option<usize>,
    selection: row_selection::RowSelection,
    selected_column: Option<usize>,
    selected_index: Option<usize>,
    structure_search: String,
    edits: ParkedEdits,
}
/// The unsaved changes a table tab keeps while another tab is on screen, with their
/// undo history. The tab on screen has none here: its changes are the app's own.
#[derive(Clone, Default)]
struct ParkedEdits {
    changes: Vec<Change>,
    history: change_history::ChangeHistory,
}
impl ParkedEdits {
    fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.history.is_empty()
    }
}
impl TableTab {
    /// Unsaved changes are waiting with this tab for it to be shown again.
    pub(super) fn has_parked_edits(&self) -> bool {
        !self.edits.changes.is_empty()
    }
}
struct TableSnapshot {
    details_loaded: bool,
    grid: Arc<Grid>,
    columns: Vec<Column>,
    indexes: Vec<db::Index>,
    triggers: Vec<Object>,
    foreign_keys: Vec<db::foreign_keys::ForeignKey>,
}
impl Rustable {
    pub(super) fn invalidate_schema_snapshots(
        &mut self,
        removed: &std::collections::HashSet<String>,
    ) {
        // A tab holding unsaved changes stays, whatever became of its table: they are
        // the user's to discard. Showing it again reports that the table is gone.
        self.table_tabs
            .retain(|tab| !removed.contains(&tab.browse.table) || tab.has_parked_edits());
        for tab in &mut self.table_tabs {
            tab.snapshot = None;
        }
        if self
            .active_table_tab
            .is_some_and(|id| !self.table_tabs.iter().any(|tab| tab.id == id))
        {
            self.active_table_tab = None;
            // The tab on screen went with its table, and its undo history with it.
            // Under a SQL editor the history is the editor's and stays.
            if self.view != View::Query && self.changes.is_empty() {
                self.clear_change_history();
            }
        }
        self.table_loaded = false;
        self.details_loaded = false;
        self.details_requested = false;
    }

    /// Context DDL can invalidate cached data even when a later statement fails.
    /// Mark only affected snapshots stale; reload on revisit, never during review.
    pub(super) fn invalidate_context_table_snapshots(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        for tab in &mut self.table_tabs {
            if names.contains(&tab.browse.table) {
                tab.snapshot = None;
            }
        }
        if names.contains(&self.browse.table) {
            self.table_loaded = false;
        }
    }

    pub(super) fn remember_table_tab(&mut self) {
        if self.browse.table.is_empty() || self.view == View::Query {
            return;
        }
        let edited = self
            .edit
            .as_ref()
            .is_some_and(|e| e.table == self.browse.table)
            || self.changes.iter().any(|c| c.table() == self.browse.table);
        let existing = self.table_tabs.iter().position(|t| {
            Some(t.id) == self.active_table_tab && t.browse.table == self.browse.table
        });
        let kept = edited || existing.is_some_and(|i| self.table_tabs[i].kept);
        let same_filter = self.filter_rules_table == self.browse.table;
        let id = existing.map(|i| self.table_tabs[i].id).unwrap_or_else(|| {
            self.next_table_tab_id = self.next_table_tab_id.wrapping_add(1);
            self.next_table_tab_id
        });
        self.active_table_tab = Some(id);
        // Grid storage is shared, not copied on every frame. Metadata is only
        // snapshotted when a database reply replaces the current grid.
        let snapshot = if self.table_loaded {
            existing
                .and_then(|i| self.table_tabs[i].snapshot.as_ref())
                .filter(|snapshot| Arc::ptr_eq(&snapshot.grid, &self.table))
                .cloned()
                .or_else(|| {
                    Some(Arc::new(TableSnapshot {
                        details_loaded: self.details_loaded,
                        grid: self.table.clone(),
                        columns: self.columns.clone(),
                        indexes: self.indexes.clone(),
                        triggers: self.triggers.clone(),
                        foreign_keys: self.foreign_keys.clone(),
                    }))
                })
        } else {
            None
        };
        let edits = existing
            .map(|i| std::mem::take(&mut self.table_tabs[i].edits))
            .unwrap_or_default();
        // Changes still parked with the tab on screen come back once nothing else is
        // staged, however the tab came to be shown.
        let waiting = !edits.is_empty();
        let strip_place = match existing {
            Some(i) => self.table_tabs[i].strip_place,
            None => self.new_table_strip_place(),
        };
        let tab = TableTab {
            id,
            strip_place,
            browse: self.browse.clone(),
            title: self.current_table_name().to_owned(),
            kept,
            tab_pinned: existing.is_some_and(|i| self.table_tabs[i].tab_pinned),
            filters: if same_filter {
                self.filter_rules.clone()
            } else {
                self.browse.filters.clone()
            },
            originals: if same_filter {
                self.filter_rules_original.clone()
            } else {
                self.browse.filters.iter().cloned().map(Some).collect()
            },
            filters_visible: self.filters_visible,
            snapshot,
            view: self.view,
            selected: self.selected,
            selection: self.row_selection.clone(),
            selected_column: self.selected_column,
            selected_index: self.selected_index,
            structure_search: self.structure_search.clone(),
            edits,
        };
        if let Some(i) = existing {
            self.table_tabs[i] = tab;
        } else {
            // In the strip's order: a table opened in a preview's place is not the last.
            let at = self
                .table_tabs
                .partition_point(|other| other.strip_place < strip_place);
            self.table_tabs.insert(at, tab);
        }
        if waiting {
            self.resume_tab_edits();
        }
    }

    /// The table tab whose rows fill the workspace. Its unsaved changes are the app's
    /// own (`changes`, their history); every other tab's are parked with the tab.
    pub(super) fn table_tab_on_screen(&self) -> Option<u64> {
        self.active_table_tab.filter(|_| self.view != View::Query)
    }

    /// Whether the tab has unsaved changes, on screen or parked. Constant time.
    pub(super) fn table_tab_unsaved(&self, tab: &TableTab) -> bool {
        tab.has_parked_edits()
            || (self.table_tab_on_screen() == Some(tab.id) && self.navigation_needs_discard(None))
    }

    fn table_tab_unsaved_id(&self, id: u64) -> bool {
        self.table_tabs
            .iter()
            .find(|tab| tab.id == id)
            .is_some_and(|tab| self.table_tab_unsaved(tab))
    }

    /// Kept so that asking whether anything is unsaved reads no tab.
    pub(super) fn recount_parked_edits(&mut self) {
        self.parked_edits = self
            .table_tabs
            .iter()
            .filter(|tab| tab.has_parked_edits())
            .count();
    }

    /// Leave the unsaved changes on screen with their table tab, before another tab is
    /// shown. They are moved whole with their undo history, never copied and never
    /// merged: a tab that still holds parked changes keeps those, and what is on
    /// screen then stays on screen.
    pub(super) fn park_tab_edits(&mut self) {
        if self.changes.is_empty() && self.change_history.is_empty() {
            return;
        }
        // The reply to a save clears the changes on screen: while one runs, they
        // stay there. Any other request leaves them alone, and they can go.
        if self.saving() {
            return;
        }
        let Some(id) = self.table_tab_on_screen() else {
            return;
        };
        let Some(tab) = self.table_tabs.iter_mut().find(|tab| tab.id == id) else {
            return;
        };
        if !tab.edits.is_empty() {
            return;
        }
        tab.edits.changes = std::mem::take(&mut self.changes);
        tab.edits.history = std::mem::take(&mut self.change_history);
        // Never the preview the next table replaces.
        tab.kept |= tab.has_parked_edits();
        // A plan prepared from these changes must not be confirmed once they are
        // off screen: the reply to a save clears the changes on screen.
        self.review = None;
        self.review_sql.clear();
        if self.protection.modal_open() {
            self.protection.clear();
        }
        self.recount_parked_edits();
    }

    /// A save is on its way to the database or its statements are being prepared:
    /// its reply reads and clears the changes on screen.
    pub(super) fn saving(&self) -> bool {
        matches!(self.pending, Some(Pending::Plan(_) | Pending::Apply))
    }

    /// The table tab that comes on screen takes its parked changes back, with their
    /// undo history. The history left on screen goes: it is that of the tab or SQL
    /// editor shown before, and undo here must never bring their changes back. While
    /// other changes are staged the tab's own wait with it: two sets are never merged
    /// into one save.
    pub(super) fn resume_tab_edits(&mut self) {
        let Some(id) = self.table_tab_on_screen() else {
            return;
        };
        let Some(tab) = self.table_tabs.iter_mut().find(|tab| tab.id == id) else {
            return;
        };
        if !self.changes.is_empty() {
            return;
        }
        let edits = std::mem::take(&mut tab.edits);
        let resumed = !edits.changes.is_empty();
        self.changes = edits.changes;
        self.change_history = edits.history;
        if resumed {
            self.review = None;
            self.review_sql.clear();
            self.recount_parked_edits();
        }
    }

    /// Drop the changes parked with one tab, or with every tab.
    pub(super) fn discard_parked_edits(&mut self, id: Option<u64>) {
        for tab in &mut self.table_tabs {
            if id.is_none_or(|id| id == tab.id) {
                tab.edits = ParkedEdits::default();
            }
        }
        self.recount_parked_edits();
    }
    pub(super) fn cache_table_result(&mut self) {
        self.cache_table(true);
    }

    /// The reply with a table's indexes and triggers changes no rows. Under a SQL
    /// editor the selection on screen is the editor's, and the tab keeps its own.
    pub(super) fn cache_table_details(&mut self) {
        self.cache_table(self.view != View::Query);
    }

    fn cache_table(&mut self, selection: bool) {
        if let Some(tab) = self
            .table_tabs
            .iter_mut()
            .find(|tab| Some(tab.id) == self.active_table_tab)
        {
            tab.snapshot = Some(Arc::new(TableSnapshot {
                details_loaded: self.details_loaded,
                grid: self.table.clone(),
                columns: self.columns.clone(),
                indexes: self.indexes.clone(),
                triggers: self.triggers.clone(),
                foreign_keys: self.foreign_keys.clone(),
            }));
            if selection {
                tab.selected = self.selected;
                tab.selection = self.row_selection.clone();
            }
        }
    }
    pub(super) fn keep_table_tab(&mut self, name: &str) {
        self.remember_table_tab();
        if let Some(tab) = self
            .table_tabs
            .iter_mut()
            .find(|t| Some(t.id) == self.active_table_tab && t.browse.table == name)
        {
            tab.kept = true;
        }
    }
    pub(super) fn restore_table_tab(&mut self, name: &str) -> bool {
        let Some(id) = self
            .table_tabs
            .iter()
            .rev()
            .find(|t| t.browse.table == name)
            .map(|t| t.id)
        else {
            return false;
        };
        self.restore_table_tab_id(id)
    }
    pub(super) fn activate_table_tab_id(&mut self, id: u64) {
        if !self.table_tabs.iter().any(|tab| tab.id == id) {
            return;
        }
        if (self.active_table_tab != Some(id) || self.view == View::Query)
            && self.defer_navigation(NavigationAction::TableTab(id))
        {
            return;
        }
        if self.pending.is_some() || !self.finish_cell_edit() {
            return;
        }
        self.remember_table_tab();
        if self.restore_table_tab_id(id) && !self.table_loaded {
            self.refresh();
        }
    }
    pub(super) fn restore_table_tab_id(&mut self, id: u64) -> bool {
        self.load_table_tab(id, true)
    }

    /// `shown` is false when a SQL editor stays on screen over the table loaded.
    fn load_table_tab(&mut self, id: u64, shown: bool) -> bool {
        let Some(index) = self.table_tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        self.park_tab_edits();
        // A rename left open names a column of the table being left.
        self.rename = None;
        self.rename_inline = false;
        // Parked changes stay in the tab, out of the copy read below.
        let edits = std::mem::take(&mut self.table_tabs[index].edits);
        let tab = self.table_tabs[index].clone();
        self.table_tabs[index].edits = edits;
        self.active_table_tab = Some(id);
        self.browse = tab.browse;
        self.table_display_name = Some((self.browse.table.clone(), tab.title));
        self.filter_rules_table = self.browse.table.clone();
        self.filter_rules = tab.filters;
        self.filter_rules_original = tab.originals;
        self.filters_visible = tab.filters_visible;
        self.view = tab.view;
        self.selected = tab.selected;
        self.row_selection = tab.selection;
        self.selected_column = tab.selected_column;
        self.selected_index = tab.selected_index;
        self.structure_search = tab.structure_search;
        self.saved_selection = None;
        self.table_loaded = tab.snapshot.is_some();
        if let Some(snapshot) = tab.snapshot {
            self.table = snapshot.grid.clone();
            self.columns = snapshot.columns.clone();
            self.indexes = snapshot.indexes.clone();
            self.triggers = snapshot.triggers.clone();
            self.details_loaded = snapshot.details_loaded;
            self.details_requested = false;
            self.foreign_keys = snapshot.foreign_keys.clone();
        } else {
            self.details_loaded = true;
            self.details_requested = false;
            self.table = Arc::default();
            self.columns.clear();
            self.indexes.clear();
            self.triggers.clear();
            self.foreign_keys.clear();
        }
        if shown {
            self.resume_tab_edits();
        }
        true
    }
    #[cfg(test)]
    pub(super) fn close_named_table_tab(&mut self, name: &str) {
        if let Some(id) = self
            .table_tabs
            .iter()
            .find(|t| t.browse.table == name)
            .map(|t| t.id)
        {
            self.close_table_tab_id(id);
        }
    }
    pub(super) fn table_close_confirmation(&mut self, ctx: &egui::Context) {
        let Some(id) = self.close_table_confirmation else {
            return;
        };
        let Some(name) = self
            .table_tabs
            .iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.browse.table.clone())
        else {
            self.close_table_confirmation = None;
            return;
        };
        if let Some(discard) = crate::session_windows::discard_confirmation(
            ctx,
            &format!("Discard changes to {name} and close?"),
            self.pending.is_some(),
        ) {
            self.resolve_table_close(id, discard);
        }
    }

    fn resolve_table_close(&mut self, id: u64, discard: bool) {
        self.close_table_confirmation = None;
        if !discard || self.pending.is_some() {
            return;
        }
        if !self.table_tabs.iter().any(|tab| tab.id == id) {
            return;
        }
        // Only this tab's changes go: what is on screen when it is the tab on screen,
        // and what is parked with it.
        if self.table_tab_on_screen() == Some(id) {
            self.edit = None;
            self.add_column = None;
            self.rename = None;
            self.rename_inline = false;
            self.changes.clear();
            self.clear_change_history();
            self.review = None;
            self.review_sql.clear();
        }
        self.discard_parked_edits(Some(id));
        self.close_table_tab_id(id);
    }

    pub(super) fn close_table_tab_id(&mut self, id: u64) {
        self.close_table_tab_preferring(id, None);
    }

    /// `successor` is the table to show if this was the loaded one; otherwise the last tab.
    pub(super) fn close_table_tab_preferring(&mut self, id: u64, successor: Option<u64>) {
        if !self.table_tabs.iter().any(|t| t.id == id) {
            return;
        }
        if self.pending.is_some() {
            return;
        }
        if self.table_tab_unsaved_id(id) {
            self.close_table_confirmation = Some(id);
            return;
        }
        let on_screen = self.table_tab_on_screen() == Some(id);
        if on_screen {
            self.clear_untouched_editors();
        }
        if !self.finish_cell_edit() {
            return;
        }
        // An open editor was staged just now: the tab has changes to ask about.
        if self.table_tab_unsaved_id(id) {
            self.close_table_confirmation = Some(id);
            return;
        }
        self.table_tabs.retain(|tab| tab.id != id);
        if on_screen {
            // Its undo history ends with it: undo in the tab shown next brings back
            // that tab's own changes and no others.
            self.clear_change_history();
        }
        if self.active_table_tab != Some(id) {
            return;
        }
        let query_active = self.view == View::Query;
        let query_selection =
            query_active.then(|| (self.selected, std::mem::take(&mut self.row_selection)));
        self.active_table_tab = None;
        self.browse = Browse::default();
        self.table = Arc::default();
        self.table_loaded = false;
        self.foreign_keys.clear();
        self.selected_column = None;
        self.selected = None;
        self.row_selection.clear();
        if let Some(next) = successor
            .filter(|id| self.table_tabs.iter().any(|t| t.id == *id))
            .or_else(|| self.table_tabs.last().map(|t| t.id))
        {
            // Under a SQL editor the table's parked changes stay parked.
            self.load_table_tab(next, !query_active);
            if query_active {
                self.view = View::Query;
            }
            if !self.table_loaded {
                self.refresh();
            }
        } else if query_active || self.tabs.iter().any(|t| t.open) {
            self.show_query();
        } else {
            self.view = View::Data;
        }
        if let Some((selected, selection)) = query_selection {
            self.selected = selected;
            self.row_selection = selection;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> Rustable {
        Rustable::with_optional_connection(
            &egui::Context::default(),
            Preferences::default(),
            None,
            None,
        )
    }
    fn insert(app: &mut Rustable, id: u64) {
        app.changes.push(Change::InsertRow {
            id,
            table: app.browse.table.clone(),
            fields: vec![],
        });
        app.record_changes();
    }

    /// Whether the tab holds changes off screen. The count the window's prompts read
    /// is checked against the tabs on the way.
    fn parked(app: &Rustable, id: u64) -> bool {
        let holding = |tab: &&TableTab| tab.has_parked_edits();
        assert_eq!(
            app.parked_edits,
            app.table_tabs.iter().filter(holding).count()
        );
        app.table_tabs
            .iter()
            .any(|tab| tab.id == id && tab.has_parked_edits())
    }

    /// A kept table tab that is already loaded, so showing it requests nothing.
    fn loaded(app: &mut Rustable, name: &str) -> u64 {
        app.prepare_table(name.into());
        app.table_loaded = true;
        app.keep_table_tab(name);
        app.active_table_tab.unwrap()
    }

    #[test]
    fn closing_a_background_tab_with_changes_asks_and_discards_only_its_own() {
        let mut app = app();
        app.engine = "SQLite".into();
        app.capabilities = crate::db::ConnectorCapabilities::SQLITE;
        app.pending = None;
        let first = loaded(&mut app, "first");
        insert(&mut app, 100);
        let second = loaded(&mut app, "second");
        insert(&mut app, 101);
        assert!(parked(&app, first) && !parked(&app, second));
        assert_eq!(app.changes.len(), 1, "each tab has its own changes");

        app.close_table_tab_id(first);
        assert_eq!(app.close_table_confirmation, Some(first));
        assert!(app.table_tabs.iter().any(|tab| tab.id == first));
        assert!(app.error.is_none());
        app.resolve_table_close(first, false);
        assert!(parked(&app, first), "cancel keeps the tab and its changes");
        assert_eq!(app.changes.len(), 1);

        app.close_table_tab_id(first);
        app.resolve_table_close(first, true);
        assert!(!app.table_tabs.iter().any(|tab| tab.id == first));
        assert_eq!(app.active_table_tab, Some(second));
        assert!(
            matches!(app.changes.as_slice(), [Change::InsertRow { id: 101, .. }]),
            "the tab on screen keeps its own"
        );
        assert_eq!(app.parked_edits, 0);
        assert!(app.has_pending_edits());

        // The tab on screen asks the same way, and loses only what it shows.
        let third = loaded(&mut app, "third");
        insert(&mut app, 102);
        app.close_table_tab_id(third);
        assert_eq!(app.close_table_confirmation, Some(third));
        app.resolve_table_close(third, true);
        assert_eq!(app.active_table_tab, Some(second));
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 101, .. }]
        ));
    }

    #[test]
    fn switching_loaded_tabs_restores_rows_selection_and_view_without_querying() {
        let mut app = app();
        app.prepare_table("first".into());
        app.table = Arc::new(Grid {
            columns: vec!["id".into()],
            rows: vec![vec![Value::Integer(42)]],
            ..Default::default()
        });
        app.table_loaded = true;
        app.selected = Some(0);
        app.row_selection.rows.insert(0);
        app.view = View::Structure;
        app.structure_search = "id".into();
        app.keep_table_tab("first");
        let first = app.active_table_tab.unwrap();
        let first_grid = app.table.clone();
        app.prepare_table("second".into());
        assert!(!app.table_loaded);
        assert!(app.table.rows.is_empty());
        app.table = Arc::new(Grid {
            columns: vec!["id".into()],
            rows: vec![vec![Value::Integer(99)]],
            ..Default::default()
        });
        app.table_loaded = true;
        app.keep_table_tab("second");
        let second = app.active_table_tab.unwrap();
        app.activate_table_tab_id(first);
        assert!(app.pending.is_none());
        assert!(Arc::ptr_eq(&app.table, &first_grid));
        assert_eq!(app.selected, Some(0));
        assert!(app.row_selection.rows.contains(&0));
        assert!(app.view == View::Structure);
        assert_eq!(app.structure_search, "id");
        app.activate_query(0);
        app.remember_table_tab(); // Rendering a query must not overwrite the table selection.
        app.activate_table_tab_id(first);
        assert_eq!(app.selected, Some(0));
        assert!(app.pending.is_none());
        app.close_table_tab_id(first);
        assert_eq!(app.active_table_tab, Some(second));
        assert_eq!(app.table.rows[0][0], Value::Integer(99));
        assert!(app.pending.is_none());
        app.refresh();
        assert!(matches!(app.pending, Some(Pending::Table)));
    }

    #[test]
    fn sidebar_reopening_loaded_empty_table_does_not_reload() {
        let mut app = app();
        app.prepare_table("empty".into());
        app.table_loaded = true;
        app.keep_table_tab("empty");
        app.prepare_table("other".into());
        app.open_table("empty".into());
        assert!(app.table_loaded);
        assert!(app.table.rows.is_empty());
        assert!(app.pending.is_none());
    }

    #[test]
    fn preview_replaces_but_kept_tabs_preserve_filters_and_page() {
        let mut app = app();
        app.prepare_table("first".into());
        app.prepare_table("second".into());
        assert_eq!(app.table_tabs.len(), 1);
        assert_eq!(app.table_tabs[0].browse.table, "second");
        app.keep_table_tab("second");
        app.browse.offset = 300;
        app.browse.filters = vec![db::filters::Filter {
            enabled: true,
            column: "id".into(),
            operator: "=".into(),
            value: "3".into(),
        }];
        app.prepare_table("third".into());
        assert_eq!(app.table_tabs.len(), 2);
        app.prepare_table("second".into());
        assert_eq!(app.browse.offset, 300);
        assert_eq!(app.browse.filters[0].value, "3");
        app.prepare_table("fourth".into());
        assert_eq!(app.table_tabs.len(), 2);
        assert!(
            app.table_tabs
                .iter()
                .any(|t| t.browse.table == "second" && t.kept)
        );
        assert!(
            app.table_tabs
                .iter()
                .any(|t| t.browse.table == "fourth" && !t.kept)
        );
    }
    #[test]
    fn staged_edits_keep_a_preview_and_request_close_confirmation() {
        let mut app = app();
        app.prepare_table("first".into());
        app.changes.push(Change::Cell {
            original_columns: None,
            table: "first".into(),
            column: "name".into(),
            original: vec![Value::Integer(1)],
            value: Value::Text("new".into()),
        });
        app.record_changes();
        assert!(app.table_tabs[0].kept);
        app.prepare_table("second".into());
        assert_eq!(app.table_tabs.len(), 2);
        app.close_named_table_tab("first");
        assert_eq!(app.table_tabs.len(), 2);
        assert!(app.error.is_none());
        assert!(app.close_table_confirmation.is_some());
        // The changes went to the background with their tab.
        assert!(app.changes.is_empty());
        app.close_table_confirmation = None;
        app.discard_parked_edits(None);
        app.close_named_table_tab("first");
        assert_eq!(app.table_tabs.len(), 1);
    }
    #[test]
    fn relationships_always_append_independent_preview_tabs() {
        let mut app = app();
        app.engine = "SQLite".into();
        app.capabilities = crate::db::ConnectorCapabilities::SQLITE;
        app.prepare_table("people".into());
        let source = app.active_table_tab.unwrap();
        let key = db::foreign_keys::ForeignKey {
            name: "manager".into(),
            schema: None,
            table: "people".into(),
            columns: vec!["manager_id".into()],
            referenced_columns: vec!["id".into()],
        };
        app.follow_foreign_key(&key, &["manager_id".into()], &[Value::Integer(9)]);
        let first = app.active_table_tab.unwrap();
        app.pending = None;
        app.follow_foreign_key(&key, &["manager_id".into()], &[Value::Integer(12)]);
        let second = app.active_table_tab.unwrap();
        app.pending = None;
        app.remember_table_tab();
        assert_eq!(app.table_tabs.len(), 3);
        assert!(app.table_tabs.iter().all(|tab| !tab.kept));
        assert_ne!(source, first);
        assert_ne!(first, second);
        assert!(app.restore_table_tab_id(first));
        assert_eq!(app.browse.filters[0].value, "9");
        assert!(app.restore_table_tab_id(second));
        assert_eq!(app.browse.filters[0].value, "12");
        assert!(app.restore_table_tab_id(source));
        assert!(app.browse.filters.is_empty());
        app.close_table_tab_id(first);
        assert_eq!(app.table_tabs.len(), 2);
        assert_eq!(app.active_table_tab, Some(source));
        assert!(app.table_tabs.iter().any(|tab| tab.id == second));
    }
    #[test]
    fn relation_prepares_filter_before_request_and_keeps_pinned_source() {
        let mut app = app();
        app.engine = "SQLite".into();
        app.capabilities = crate::db::ConnectorCapabilities::SQLITE;
        app.prepare_table("child".into());
        app.keep_table_tab("child");
        let key = db::foreign_keys::ForeignKey {
            name: "fk".into(),
            schema: None,
            table: "parent".into(),
            columns: vec!["parent_id".into()],
            referenced_columns: vec!["id".into()],
        };
        app.follow_foreign_key(&key, &["parent_id".into()], &[Value::Integer(9)]);
        assert_eq!(app.browse.table, "parent");
        assert!(app.filters_visible);
        assert_eq!(app.browse.filters[0].column, "id");
        assert_eq!(app.browse.filters[0].value, "9");
        assert!(matches!(app.pending, Some(Pending::Table)));
        assert_eq!(app.table_tabs.len(), 2);
        assert!(app.prefs.query_history.is_empty());
    }
    fn settle(app: &mut Rustable) {
        let until = Instant::now() + std::time::Duration::from_secs(5);
        while app.pending.is_some() {
            app.poll();
            assert!(Instant::now() < until, "database worker did not finish");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    type Store = (
        egui::Context,
        tempfile::NamedTempFile,
        rusqlite::Connection,
        Rustable,
    );

    /// Acme's customers and orders in a SQLite file, a second connection to see what
    /// reaches the file, and the customers table on screen.
    fn store() -> Store {
        let file = tempfile::NamedTempFile::new().unwrap();
        let observer = rusqlite::Connection::open(file.path()).unwrap();
        observer
            .execute_batch(
                "CREATE TABLE customers(id INTEGER PRIMARY KEY, name TEXT);
                INSERT INTO customers VALUES (1, 'Acme'), (2, 'Apex');
                CREATE TABLE orders(id INTEGER PRIMARY KEY, item TEXT);
                INSERT INTO orders VALUES (10, 'Atlas'), (11, 'Borealis');",
            )
            .unwrap();
        let ctx = egui::Context::default();
        let mut app = Rustable::with_initial_connection(
            &ctx,
            Preferences::default(),
            Command::Open(Some(file.path().into())),
            None,
        );
        settle(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        app.safe = false;
        show(&mut app, "customers");
        (ctx, file, observer, app)
    }

    fn show(app: &mut Rustable, table: &str) {
        app.open_table(table.into());
        assert!(app.navigation_confirmation.is_none(), "nothing to ask");
        settle(app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(app.browse.table, table);
    }

    fn draft(app: &Rustable, row: usize, column: &str, text: &str) -> CellEdit {
        let index = app
            .table
            .columns
            .iter()
            .position(|name| name == column)
            .unwrap();
        CellEdit {
            bulk_rows: vec![],
            bulk_changed: false,
            undo_initialized: false,
            insert_id: None,
            advance: 0,
            table: app.browse.table.clone(),
            row: app.table.rows[row].clone(),
            original_value: app.table.rows[row][index].clone(),
            column: column.into(),
            text: text.into(),
            kind: 3,
            focus: false,
            inspector: false,
        }
    }

    /// Type into a cell of the table on screen and leave the cell.
    fn stage(app: &mut Rustable, row: usize, column: &str, text: &str) {
        app.edit = Some(draft(app, row, column, text));
        assert!(app.finish_cell_edit(), "{:?}", app.error);
    }

    fn save(app: &mut Rustable) {
        app.confirm_changes_for_test();
        settle(app);
    }

    fn value(observer: &rusqlite::Connection, sql: &str) -> String {
        observer.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    const CUSTOMER_1: &str = "SELECT name FROM customers WHERE id = 1";
    const CUSTOMER_2: &str = "SELECT name FROM customers WHERE id = 2";
    const ORDER_10: &str = "SELECT item FROM orders WHERE id = 10";

    #[test]
    fn another_table_opens_beside_unsaved_changes_which_return_with_their_tab() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        let rows = app.table.clone();

        app.open_table("orders".into());
        assert!(app.navigation_confirmation.is_none(), "nothing to ask");
        settle(&mut app);
        assert_eq!(app.browse.table, "orders");
        assert_eq!(app.table_tabs.len(), 2, "it opened in a tab of its own");
        assert!(app.changes.is_empty(), "the tab on screen has no changes");
        assert!(parked(&app, customers));
        assert!(app.has_pending_edits() && app.close_blocked());
        assert_eq!(value(&observer, CUSTOMER_1), "Acme", "nothing was written");

        app.open_table("customers".into());
        assert!(app.pending.is_none(), "its rows were kept");
        assert_eq!(app.active_table_tab, Some(customers));
        assert!(Arc::ptr_eq(&app.table, &rows));
        assert_eq!(app.changes, staged, "exactly as they were");
        assert!(!parked(&app, customers));
        assert_eq!(app.parked_edits, 0);
        save(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme Ltd");
        assert!(!app.has_pending_edits());
    }

    #[test]
    fn saving_and_discarding_act_on_the_tab_on_screen_only() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        stage(&mut app, 0, "item", "Cobalt");
        save(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, ORDER_10), "Cobalt");
        assert_eq!(value(&observer, CUSTOMER_1), "Acme", "not saved from here");
        assert!(app.changes.is_empty());
        assert!(parked(&app, customers) && app.has_pending_edits());

        stage(&mut app, 1, "item", "Delta");
        app.discard_changes();
        assert!(app.changes.is_empty());
        assert!(parked(&app, customers), "not discarded from here");

        app.activate_table_tab_id(customers);
        assert_eq!(app.changes, staged);
        app.discard_changes();
        assert!(!app.has_pending_edits());
        assert_eq!(value(&observer, CUSTOMER_1), "Acme");
    }

    #[test]
    fn a_schema_change_reloads_a_background_tab_and_leaves_its_changes() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        observer
            .execute_batch(
                "ALTER TABLE orders ADD COLUMN note TEXT; CREATE TABLE parts(id INTEGER);",
            )
            .unwrap();
        app.refresh_schema();
        assert!(
            app.navigation_confirmation.is_none(),
            "the tab on screen has nothing unsaved"
        );
        settle(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(app.objects.iter().any(|object| object.name == "parts"));
        assert!(parked(&app, customers));

        app.activate_table_tab_id(customers);
        assert!(
            matches!(app.pending, Some(Pending::Table)),
            "rows from before the schema change are not shown"
        );
        settle(&mut app);
        assert_eq!(app.changes, staged);
        save(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme Ltd");
        assert_eq!(value(&observer, CUSTOMER_2), "Apex");
    }

    #[test]
    fn a_change_staged_before_its_table_was_altered_is_refused_and_kept() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        observer
            .execute_batch("ALTER TABLE customers ADD COLUMN city TEXT")
            .unwrap();
        app.refresh_schema();
        settle(&mut app);
        app.activate_table_tab_id(customers);
        settle(&mut app);
        assert_eq!(app.table.columns, ["id", "name", "city"]);
        assert_eq!(app.changes.len(), 1, "the change is still the tab's");
        // The change names its row by the columns the table had then.
        save(&mut app);
        assert!(app.error.is_some());
        assert_eq!(value(&observer, CUSTOMER_1), "Acme", "nothing was written");
        assert_eq!(value(&observer, CUSTOMER_2), "Apex");
        assert_eq!(app.changes.len(), 1, "a refused change stays pending");
    }

    #[test]
    fn a_tab_with_unsaved_changes_outlives_its_table() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        observer.execute_batch("DROP TABLE customers").unwrap();
        app.refresh_schema();
        settle(&mut app);
        assert!(!app.objects.iter().any(|object| object.name == "customers"));
        assert!(
            parked(&app, customers),
            "its changes are not dropped unasked"
        );
        assert!(app.has_pending_edits());
        assert_eq!(app.browse.table, "orders");

        app.activate_table_tab_id(customers);
        settle(&mut app);
        assert!(app.error.is_some(), "the table is gone");
        assert_eq!(app.changes.len(), 1);
        app.close_table_tab_id(customers);
        assert_eq!(app.close_table_confirmation, Some(customers));
        app.resolve_table_close(customers, true);
        assert!(!app.table_tabs.iter().any(|tab| tab.id == customers));
        assert!(!app.has_pending_edits());
    }

    #[test]
    fn refreshing_another_tab_asks_nothing_and_leaves_parked_changes() {
        let (_ctx, _file, _observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        app.refresh_current_view();
        assert!(app.navigation_confirmation.is_none());
        assert!(matches!(app.pending, Some(Pending::Table)));
        settle(&mut app);
        assert!(parked(&app, customers));

        // Refreshing the tab that has them asks, as before.
        app.activate_table_tab_id(customers);
        app.refresh_current_view();
        assert!(app.navigation_confirmation.is_some());
        assert!(app.pending.is_none());
        app.resolve_navigation(false);
        assert_eq!(app.changes, staged);
    }

    #[test]
    fn reconnecting_asks_before_parked_changes_are_dropped() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        assert!(app.changes.is_empty());

        app.dispatch(Command::Open(None), Pending::Connect(None));
        assert!(app.navigation_confirmation.is_some());
        assert!(app.pending.is_none(), "nothing is sent before the answer");
        app.resolve_navigation(false);
        assert!(parked(&app, customers), "cancel keeps them");

        app.dispatch(Command::Open(None), Pending::Connect(None));
        app.resolve_navigation(true);
        assert!(matches!(app.pending, Some(Pending::Connect(_))));
        settle(&mut app);
        assert!(!app.has_pending_edits());
        assert_eq!(app.parked_edits, 0);
        assert!(app.table_tabs.iter().all(|tab| !tab.has_parked_edits()));
        assert_eq!(value(&observer, CUSTOMER_1), "Acme");
    }

    #[test]
    fn a_failed_save_keeps_the_changes_of_every_tab() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        stage(&mut app, 0, "item", "Cobalt");
        let staged = app.changes.clone();
        // The row changes under the tab on screen: its save is refused.
        observer
            .execute("UPDATE orders SET item = 'Delta' WHERE id = 10", [])
            .unwrap();
        save(&mut app);
        assert!(app.error.is_some());
        assert_eq!(value(&observer, ORDER_10), "Delta", "nothing was written");
        assert_eq!(app.changes, staged, "the tab on screen keeps its changes");
        assert!(parked(&app, customers), "and so does the other tab");
        assert_eq!(value(&observer, CUSTOMER_1), "Acme");

        app.activate_table_tab_id(customers);
        assert_eq!(app.changes.len(), 1);
        save(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme Ltd");
    }

    #[test]
    fn the_same_table_in_two_tabs_keeps_two_sets_of_changes() {
        let (_ctx, _file, observer, mut app) = store();
        let first = app.active_table_tab.unwrap();
        stage(&mut app, 0, "name", "Acme One");
        // A second tab of the same table, as following a relationship to it opens.
        app.remember_table_tab();
        app.prepare_new_table("customers".into());
        app.refresh();
        settle(&mut app);
        let second = app.active_table_tab.unwrap();
        assert_ne!(first, second);
        assert!(
            app.changes.is_empty(),
            "the first tab's change is not shown here"
        );
        assert!(parked(&app, first));

        stage(&mut app, 1, "name", "Apex Two");
        save(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, CUSTOMER_2), "Apex Two");
        assert_eq!(
            value(&observer, CUSTOMER_1),
            "Acme",
            "the first tab's change is not saved through this one"
        );
        assert!(parked(&app, first));

        // Both tabs change the same row; this one saves first.
        stage(&mut app, 0, "name", "Acme Two");
        save(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme Two");

        app.activate_table_tab_id(first);
        settle(&mut app);
        assert!(
            matches!(app.changes.as_slice(), [Change::Cell { value: Value::Text(name), .. }] if name == "Acme One")
        );
        save(&mut app);
        assert!(
            app.error.is_some(),
            "the row is not the one this tab loaded"
        );
        assert_eq!(
            value(&observer, CUSTOMER_1),
            "Acme Two",
            "nothing is overwritten"
        );
        assert_eq!(
            app.changes.len(),
            1,
            "the change stays for the user to decide"
        );
    }

    #[test]
    fn a_reloaded_tab_keeps_a_change_whose_row_is_no_longer_shown() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        observer
            .execute("DELETE FROM customers WHERE id = 1", [])
            .unwrap();
        // Its rows are read again when it is shown, as after a statement that changed them.
        app.invalidate_context_table_snapshots(&["customers".into()]);
        app.activate_table_tab_id(customers);
        assert!(matches!(app.pending, Some(Pending::Table)));
        settle(&mut app);
        assert_eq!(app.table.rows.len(), 1);
        assert_eq!(app.changes, staged, "the change is still listed");
        let Change::Cell { original, .. } = &app.changes[0] else {
            unreachable!()
        };
        assert!(
            app.table.rows.iter().all(|row| row != original),
            "and is shown on none of the rows"
        );
        save(&mut app);
        assert!(app.error.is_some());
        assert_eq!(
            value(&observer, CUSTOMER_2),
            "Apex",
            "no other row takes it"
        );
        assert_eq!(
            value(&observer, "SELECT count(*) || '' FROM customers"),
            "1"
        );
        assert_eq!(app.changes, staged);
    }

    #[test]
    fn leaving_a_tab_stages_its_open_editor_or_stays() {
        let (_ctx, _file, observer, mut app) = store();
        let customers = app.active_table_tab.unwrap();
        // Typed and left open: it becomes one of the tab's changes, as on another cell.
        app.edit = Some(draft(&app, 0, "name", "Acme Ltd"));
        show(&mut app, "orders");
        assert!(app.edit.is_none() && app.changes.is_empty());
        assert!(parked(&app, customers));
        app.activate_table_tab_id(customers);
        assert!(
            matches!(app.changes.as_slice(), [Change::Cell { value: Value::Text(name), .. }] if name == "Acme Ltd")
        );
        assert_eq!(value(&observer, CUSTOMER_1), "Acme");

        // A value that cannot be staged: the tab stays, with the editor and its message.
        app.edit = Some(draft(&app, 1, "id", "not a number"));
        app.edit.as_mut().unwrap().kind = 1;
        app.open_table("orders".into());
        assert_eq!(app.browse.table, "customers");
        assert!(app.navigation_confirmation.is_none() && app.pending.is_none());
        assert_eq!(app.edit.as_ref().unwrap().text, "not a number");
        assert!(app.error.is_some());
        assert_eq!(app.changes.len(), 1);
        app.new_tab();
        assert!(app.view != View::Query);
        assert_eq!(app.edit.as_ref().unwrap().text, "not a number");

        // Opened and not typed in: nothing to keep.
        app.error = None;
        app.edit = None;
        app.discard_changes();
        app.edit = Some(draft(&app, 1, "name", "Apex"));
        show(&mut app, "orders");
        assert!(app.edit.is_none());
        assert!(!app.has_pending_edits());
    }

    #[test]
    fn closing_the_window_counts_changes_in_background_tabs() {
        let mut app = app();
        app.pending = None;
        let first = loaded(&mut app, "first");
        insert(&mut app, 100);
        loaded(&mut app, "second");
        assert!(app.changes.is_empty() && parked(&app, first));
        assert!(app.has_pending_edits());
        assert!(app.close_blocked() && !app.close_work_blocked());
        // The answer to the window's discard prompt.
        app.discard_for_close();
        assert!(!parked(&app, first));
        assert!(!app.has_pending_edits() && !app.close_blocked());
    }

    #[test]
    fn a_sql_editor_opens_over_unsaved_changes_and_they_return_with_the_table() {
        let mut app = app();
        app.pending = None;
        let first = loaded(&mut app, "first");
        insert(&mut app, 100);
        app.new_tab();
        assert!(app.navigation_confirmation.is_none(), "nothing to ask");
        assert!(app.view == View::Query);
        assert!(app.changes.is_empty() && parked(&app, first));
        assert!(app.has_pending_edits());

        // Closing the last editor shows the table again.
        app.close_tab(app.tab);
        assert!(app.view != View::Query);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 100, .. }]
        ));
        assert!(!parked(&app, first));

        app.show_query();
        assert!(app.view == View::Query && parked(&app, first));
        // What is staged from an editor belongs to no tab: leaving it still asks, and
        // it never joins the table's own changes.
        app.changes.push(Change::InsertRow {
            id: 101,
            table: "second".into(),
            fields: vec![],
        });
        app.record_changes();
        app.activate_table_tab_id(first);
        assert!(app.navigation_confirmation.is_some());
        assert!(app.view == View::Query && parked(&app, first));
        app.resolve_navigation(false);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 101, .. }]
        ));
        app.close_tab(app.tab);
        assert!(app.navigation_confirmation.is_some(), "closing it asks too");
        app.resolve_navigation(true);
        assert!(app.view != View::Query);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 100, .. }]
        ));
        assert_eq!(app.parked_edits, 0);
    }

    #[test]
    fn no_tab_is_left_while_a_save_is_running() {
        let mut app = app();
        app.pending = None;
        let first = loaded(&mut app, "first");
        let second = loaded(&mut app, "second");
        app.activate_table_tab_id(first);
        insert(&mut app, 100);
        // The reply to a save clears the changes on screen: they must be the ones sent.
        app.pending = Some(Pending::Apply);
        app.open_table("second".into());
        app.activate_table_tab_id(second);
        app.new_tab();
        app.show_query();
        app.park_tab_edits();
        assert_eq!(app.active_table_tab, Some(first));
        assert!(app.view != View::Query);
        assert_eq!(app.changes.len(), 1);
        assert_eq!(app.parked_edits, 0);
        app.pending = None;
    }

    #[test]
    fn a_save_awaiting_confirmation_is_dropped_when_its_tab_leaves_the_screen() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        app.preview_changes();
        settle(&mut app);
        assert!(app.protection.modal_open(), "the statements wait for a yes");
        // The reply to a save clears the changes on screen, so the statements of a
        // tab that left it are never sent.
        show(&mut app, "orders");
        assert!(!app.protection.modal_open());
        assert!(parked(&app, customers));
        app.confirm_changes_for_test();
        settle(&mut app);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme", "nothing was written");
        assert!(parked(&app, customers));
    }

    #[test]
    fn following_a_relationship_leaves_unsaved_changes_with_the_tab_left() {
        let mut app = app();
        app.engine = "SQLite".into();
        app.capabilities = crate::db::ConnectorCapabilities::SQLITE;
        app.pending = None;
        let people = loaded(&mut app, "people");
        insert(&mut app, 100);
        let key = db::foreign_keys::ForeignKey {
            name: "manager".into(),
            schema: None,
            table: "people".into(),
            columns: vec!["manager_id".into()],
            referenced_columns: vec!["id".into()],
        };
        app.follow_foreign_key(&key, &["manager_id".into()], &[Value::Integer(9)]);
        app.pending = None;
        assert_ne!(app.active_table_tab, Some(people));
        assert_eq!(app.browse.table, "people");
        assert!(
            app.changes.is_empty(),
            "the same table, and not its changes"
        );
        assert!(parked(&app, people));
        app.table_loaded = true;
        app.activate_table_tab_id(people);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 100, .. }]
        ));
    }

    #[test]
    fn changes_wait_with_their_tab_and_are_never_merged() {
        let mut app = app();
        app.pending = None;
        let first = loaded(&mut app, "first");
        insert(&mut app, 100);
        app.show_query();
        assert!(parked(&app, first));
        // Something staged from an editor reaches the table view unasked, as from the
        // application menu: the tab's own changes stay parked until it is gone.
        app.changes.push(Change::InsertRow {
            id: 101,
            table: "second".into(),
            fields: vec![],
        });
        app.record_changes();
        app.view = View::Data;
        app.remember_table_tab();
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 101, .. }]
        ));
        assert!(parked(&app, first));
        assert!(app.has_pending_edits());
        app.discard_changes();
        app.remember_table_tab();
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 100, .. }]
        ));
        assert!(!parked(&app, first));
    }

    /// The undo shortcut, pressed once. A context of its own each time: a second
    /// press on one context is a key repeat, which the shortcut ignores.
    fn undo(app: &mut Rustable) {
        history_key(&egui::Context::default(), app, false);
    }

    #[test]
    fn a_new_column_row_left_empty_is_dropped_and_one_typed_into_holds_the_tab() {
        let (_ctx, _file, _observer, mut app) = store();
        let customers = app.active_table_tab.unwrap();
        // Opened and left as it was: nothing to keep, nothing to say.
        app.view = View::Structure;
        app.add_column = Some(ColumnDraft::opened_empty("customers".into()));
        assert!(
            !app.table_tab_unsaved_id(customers),
            "no mark for an empty row"
        );
        show(&mut app, "orders");
        assert!(app.add_column.is_none());
        assert!(!parked(&app, customers) && !app.has_pending_edits());

        // A type chosen and no name yet: the tab stays, with the row's own message.
        let orders = app.active_table_tab.unwrap();
        app.view = View::Structure;
        app.add_column = Some(ColumnDraft {
            data_type: "INTEGER".into(),
            ..ColumnDraft::new("orders".into())
        });
        app.open_table("customers".into());
        assert_eq!(app.browse.table, "orders");
        assert!(app.navigation_confirmation.is_none() && app.pending.is_none());
        assert!(app.add_column.as_ref().unwrap().error.is_some());

        // Named: it is staged and stays with its tab.
        app.add_column.as_mut().unwrap().name = "units".into();
        show(&mut app, "customers");
        assert!(app.add_column.is_none() && app.changes.is_empty());
        assert!(parked(&app, orders));
        app.activate_table_tab_id(orders);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::AddColumn { definition, .. }] if definition.name == "units"
        ));

        // Closing a tab drops an empty row the same way.
        app.discard_changes();
        app.add_column = Some(ColumnDraft::opened_empty("orders".into()));
        app.close_table_tab_id(orders);
        assert!(app.close_table_confirmation.is_none());
        assert!(!app.table_tabs.iter().any(|tab| tab.id == orders));
        assert!(app.add_column.is_none());
    }

    #[test]
    fn a_relationship_followed_from_an_editor_asks_about_its_staged_changes_first() {
        let mut app = app();
        app.engine = "SQLite".into();
        app.capabilities = crate::db::ConnectorCapabilities::SQLITE;
        app.pending = None;
        let people = loaded(&mut app, "people");
        app.show_query();
        app.changes.push(Change::InsertRow {
            id: 101,
            table: "teams".into(),
            fields: vec![],
        });
        app.record_changes();
        let key = db::foreign_keys::ForeignKey {
            name: "manager".into(),
            schema: None,
            table: "people".into(),
            columns: vec!["manager_id".into()],
            referenced_columns: vec!["id".into()],
        };
        app.follow_foreign_key(&key, &["manager_id".into()], &[Value::Integer(9)]);
        assert!(
            app.navigation_confirmation.is_some(),
            "as opening a table asks"
        );
        assert!(app.view == View::Query && app.pending.is_none());
        assert_eq!(app.table_tabs.len(), 1);
        app.resolve_navigation(false);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 101, .. }]
        ));

        app.follow_foreign_key(&key, &["manager_id".into()], &[Value::Integer(9)]);
        app.resolve_navigation(true);
        app.pending = None;
        let relationship = app.active_table_tab.unwrap();
        assert_ne!(relationship, people);
        assert!(app.view != View::Query);
        assert!(app.changes.is_empty() && !parked(&app, relationship));
        assert!(!app.has_pending_edits());
        // Nor does undo there bring back what the editor gave up.
        undo(&mut app);
        assert!(app.changes.is_empty());
    }

    #[test]
    fn undo_in_a_table_tab_never_brings_back_what_an_editor_discarded() {
        let mut app = app();
        app.pending = None;
        let first = loaded(&mut app, "first");
        app.show_query();
        app.changes.push(Change::InsertRow {
            id: 101,
            table: "second".into(),
            fields: vec![],
        });
        app.record_changes();
        app.discard_changes();
        // In the editor the discard can be undone and discarded again.
        undo(&mut app);
        assert_eq!(app.changes.len(), 1);
        app.discard_changes();
        app.activate_table_tab_id(first);
        assert!(app.navigation_confirmation.is_none() && app.view != View::Query);
        undo(&mut app);
        assert!(app.changes.is_empty(), "{:?}", app.changes);
        // The same when the table comes back because the last editor closed.
        app.show_query();
        app.changes.push(Change::InsertRow {
            id: 102,
            table: "second".into(),
            fields: vec![],
        });
        app.record_changes();
        app.discard_changes();
        app.close_tab(app.tab);
        assert!(app.view != View::Query);
        undo(&mut app);
        assert!(app.changes.is_empty(), "{:?}", app.changes);
    }

    #[test]
    fn undo_does_not_bring_back_the_changes_of_a_tab_that_went_with_its_table() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        app.discard_changes();
        observer.execute_batch("DROP TABLE customers").unwrap();
        app.refresh_schema();
        assert!(app.navigation_confirmation.is_none(), "nothing is staged");
        settle(&mut app);
        assert!(app.browse.table.is_empty() && app.active_table_tab.is_none());
        undo(&mut app);
        assert!(app.changes.is_empty(), "{:?}", app.changes);
        // Nor in the table opened next.
        show(&mut app, "orders");
        undo(&mut app);
        assert!(app.changes.is_empty(), "{:?}", app.changes);
    }

    #[test]
    fn an_editor_shown_while_rows_load_takes_neither_changes_nor_their_undo() {
        let mut app = app();
        app.pending = None;
        let first = loaded(&mut app, "first");
        insert(&mut app, 100);
        app.discard_changes();
        assert!(app.changes.is_empty() && !app.change_history.is_empty());
        // Nothing staged, something to undo, and a request that is not a save.
        app.pending = Some(Pending::Table);
        app.show_query();
        app.pending = None;
        assert!(app.view == View::Query);
        undo(&mut app);
        assert!(app.changes.is_empty(), "the tab's undo is not the editor's");
        app.activate_table_tab_id(first);
        undo(&mut app);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 100, .. }]
        ));

        // With the change staged, the same: it goes to the background with its tab.
        app.pending = Some(Pending::Table);
        app.show_query();
        app.pending = None;
        assert!(app.view == View::Query);
        assert!(app.changes.is_empty() && parked(&app, first));
    }

    #[test]
    fn the_add_column_command_from_an_editor_asks_before_the_table_is_shown() {
        let (_ctx, _file, _observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        app.new_tab();
        assert!(app.view == View::Query && parked(&app, customers));
        app.changes.push(Change::InsertRow {
            id: 101,
            table: "orders".into(),
            fields: vec![],
        });
        app.record_changes();

        assert!(!app.start_column_draft());
        assert!(app.navigation_confirmation.is_some());
        assert!(app.view == View::Query && app.add_column.is_none());
        assert!(
            parked(&app, customers),
            "the table's own changes stay parked"
        );
        app.resolve_navigation(false);
        assert!(matches!(
            app.changes.as_slice(),
            [Change::InsertRow { id: 101, .. }]
        ));

        // Discarded: the table is shown with its own changes and nothing else.
        assert!(!app.start_column_draft());
        app.resolve_navigation(true);
        settle(&mut app);
        assert!(app.view != View::Query);
        assert_eq!(app.changes, staged);
        assert!(app.add_column.is_none());

        // With nothing staged in the editor the command goes straight through.
        app.show_query();
        assert!(app.changes.is_empty() && parked(&app, customers));
        assert!(app.start_column_draft());
        assert!(app.view == View::Structure);
        assert_eq!(app.add_column.as_ref().unwrap().table, "customers");
        assert_eq!(app.changes, staged);
    }

    // ---- Second review of the unsaved-changes-per-tab change: findings ----

    fn label_center(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == needle => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| label_center(shape, needle)),
            _ => None,
        }
    }

    /// One frame of the saved-queries sidebar, as the app draws it.
    fn library_frame(
        ctx: &egui::Context,
        app: &mut Rustable,
        time: &mut f64,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        *time += 0.04;
        ctx.run(
            egui::RawInput {
                time: Some(*time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(500.0, 700.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.query_library_sidebar(ui));
            },
        )
    }

    /// Click the sidebar row with this text, `times` in a row.
    fn library_click(
        ctx: &egui::Context,
        app: &mut Rustable,
        time: &mut f64,
        needle: &str,
        times: usize,
    ) {
        let mut output = library_frame(ctx, app, time, vec![]);
        for _ in 0..8 {
            output = library_frame(ctx, app, time, vec![]);
        }
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| label_center(&shape.shape, needle))
            .unwrap_or_else(|| panic!("no {needle} in the sidebar"));
        for _ in 0..times {
            for pressed in [true, false] {
                library_frame(
                    ctx,
                    app,
                    time,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        }
        library_frame(ctx, app, time, vec![]);
    }

    /// Finding 1. A recovered query is opened from the sidebar while a request is
    /// running (here: the rows of the tab just shown are still loading). That route
    /// puts the editor on screen without the checks every other route makes, and
    /// `park_tab_edits` refuses to park while a request runs: the table tab's changes
    /// stay on screen as if they had been staged in the editor. Going back to the tab
    /// they belong to then asks to discard them.
    #[test]
    fn review_a_recovered_query_opened_while_rows_load_leaves_the_tabs_changes_with_the_tab() {
        let (ctx, _file, observer, mut app) = store();
        let library = tempfile::tempdir().unwrap();
        app.prefs.query_directory = Some(library.path().to_owned());
        app.prefs.favorites = vec!["SELECT 'Atlas'".into()];
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        assert!(parked(&app, customers));
        // The customers rows are read again when the tab is shown, as after a schema
        // refresh or a statement that changed them.
        app.invalidate_context_table_snapshots(&["customers".into()]);
        app.activate_table_tab_id(customers);
        assert!(matches!(app.pending, Some(Pending::Table)), "rows loading");
        assert_eq!(app.changes, staged, "the tab is on screen with its changes");

        // Meanwhile, in the sidebar: Recovered unsaved queries, double-click the first.
        let mut time = 0.0;
        library_click(&ctx, &mut app, &mut time, "Recovered unsaved queries", 1);
        library_click(&ctx, &mut app, &mut time, "Recovered query 1", 2);
        assert!(
            app.view == View::Query,
            "the recovered query is in an editor"
        );
        assert!(matches!(app.pending, Some(Pending::Table)), "still loading");
        settle(&mut app);

        // The changes belong to the customers tab. Showing it again asks nothing and
        // has them, exactly as when the editor is opened any other way.
        app.activate_table_tab_id(customers);
        assert!(
            app.navigation_confirmation.is_none(),
            "going back to the tab asks to discard the tab's own changes"
        );
        settle(&mut app);
        assert!(app.view != View::Query);
        assert_eq!(app.changes, staged);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme");
    }

    /// Finding 1, what the prompt does: "Discard" drops the table tab's changes.
    #[test]
    fn review_the_discard_prompt_after_that_route_drops_the_table_tabs_changes() {
        let (ctx, _file, _observer, mut app) = store();
        let library = tempfile::tempdir().unwrap();
        app.prefs.query_directory = Some(library.path().to_owned());
        app.prefs.favorites = vec!["SELECT 'Atlas'".into()];
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        app.invalidate_context_table_snapshots(&["customers".into()]);
        app.activate_table_tab_id(customers);
        let mut time = 0.0;
        library_click(&ctx, &mut app, &mut time, "Recovered unsaved queries", 1);
        library_click(&ctx, &mut app, &mut time, "Recovered query 1", 2);
        settle(&mut app);
        assert!(app.view == View::Query);
        app.activate_table_tab_id(customers);
        // Whatever is asked, the user typed nothing in this editor: answering
        // "Discard" must not cost the table tab its staged edit.
        if app.navigation_confirmation.is_some() {
            app.resolve_navigation(true);
            settle(&mut app);
        }
        assert_eq!(app.active_table_tab, Some(customers));
        assert!(
            app.has_pending_edits(),
            "the customers edit is gone: the prompt named no tab and discarded it"
        );
    }

    /// Finding 2. A relationship followed from a query result takes the changes
    /// staged in the SQL editor to the table tab it opens, unasked, and they are then
    /// parked with that tab: the editor no longer has the edit made in it, and the
    /// relationship tab is the one that saves or discards it.
    #[test]
    fn review_a_relationship_followed_from_a_query_result_keeps_the_editors_changes_out_of_the_tab()
    {
        let (_ctx, _file, _observer, mut app) = store();
        app.new_tab();
        let index = app.tab;
        app.tabs[index].sql = "SELECT id, item FROM orders".into();
        app.run_query(true);
        settle(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(app.edit_table(), "orders", "the result can be edited");
        let grid = app.grid();
        app.edit = Some(CellEdit {
            bulk_rows: vec![],
            bulk_changed: false,
            undo_initialized: false,
            insert_id: None,
            advance: 0,
            table: "orders".into(),
            row: grid.rows[0].clone(),
            original_value: grid.rows[0][1].clone(),
            column: "item".into(),
            text: "Cobalt".into(),
            kind: 3,
            focus: false,
            inspector: false,
        });
        assert!(app.finish_cell_edit(), "{:?}", app.error);
        let staged = app.changes.clone();
        assert_eq!(staged.len(), 1);

        // The arrow in a result cell: the row's customer.
        let key = db::foreign_keys::ForeignKey {
            name: "customer".into(),
            schema: None,
            table: "customers".into(),
            columns: vec!["id".into()],
            referenced_columns: vec!["id".into()],
        };
        app.follow_foreign_key(&key, &grid.columns, &grid.rows[0]);
        // Either it asks first, as opening a table or a table tab from an editor
        // does, or the change stays the editor's.
        if app.navigation_confirmation.is_none() {
            settle(&mut app);
            assert_eq!(app.browse.table, "customers");
            let relationship = app.active_table_tab.unwrap();
            app.show_query();
            assert!(app.view == View::Query);
            assert!(
                !parked(&app, relationship),
                "the edit staged in the editor now belongs to the customers tab"
            );
            assert_eq!(app.changes, staged, "the editor still has its edit");
        }
    }

    /// Finding 1, the control: the same double-click with no request running parks
    /// the changes with their tab, and going back asks nothing.
    #[test]
    fn review_control_a_recovered_query_opened_with_no_request_running_parks_the_changes() {
        let (ctx, _file, _observer, mut app) = store();
        let library = tempfile::tempdir().unwrap();
        app.prefs.query_directory = Some(library.path().to_owned());
        app.prefs.favorites = vec!["SELECT 'Atlas'".into()];
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        let mut time = 0.0;
        library_click(&ctx, &mut app, &mut time, "Recovered unsaved queries", 1);
        library_click(&ctx, &mut app, &mut time, "Recovered query 1", 2);
        assert!(app.view == View::Query);
        assert!(app.changes.is_empty() && parked(&app, customers));
        app.activate_table_tab_id(customers);
        assert!(app.navigation_confirmation.is_none());
        assert_eq!(app.changes, staged);
    }

    // ---- Re-check of the fixes (3811473..6d27fad) ----

    /// Sound: an editor may now be shown while a table tab's rows load. The reply
    /// lands under the editor, on the tab it was asked for, and the tab's parked
    /// changes are neither the editor's nor touched.
    #[test]
    fn recheck_rows_that_arrive_under_an_editor_reach_their_own_tab_and_leave_its_changes() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        app.invalidate_context_table_snapshots(&["customers".into()]);
        app.activate_table_tab_id(customers);
        assert!(matches!(app.pending, Some(Pending::Table)));
        assert_eq!(app.changes, staged);

        app.show_query();
        assert!(app.view == View::Query, "not held back by the row load");
        assert!(matches!(app.pending, Some(Pending::Table)), "still loading");
        assert!(app.changes.is_empty() && parked(&app, customers));
        settle(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(app.view == View::Query);
        assert!(app.changes.is_empty() && parked(&app, customers));
        assert_eq!(app.active_table_tab, Some(customers));
        assert!(app.table_loaded && app.browse.table == "customers");

        // Closing the editor shows the tab, loaded, with its changes.
        app.close_tab(app.tab);
        assert!(app.view != View::Query && app.pending.is_none());
        assert_eq!(app.table.rows.len(), 2);
        assert_eq!(app.changes, staged);
        save(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme Ltd");
        assert_eq!(value(&observer, ORDER_10), "Atlas");
    }

    /// Sound: the same when the load fails under the editor. The tab is not left
    /// loading, keeps its changes, and asks for its rows again when shown.
    #[test]
    fn recheck_a_row_load_that_fails_under_an_editor_leaves_the_tab_its_changes_and_a_way_back() {
        let (_ctx, _file, observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let staged = app.changes.clone();
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        app.invalidate_context_table_snapshots(&["customers".into()]);
        observer
            .execute_batch("ALTER TABLE customers RENAME TO clients")
            .unwrap();
        app.activate_table_tab_id(customers);
        assert!(matches!(app.pending, Some(Pending::Table)));
        app.show_query();
        assert!(app.view == View::Query);
        settle(&mut app);
        assert!(app.error.is_some(), "the table is gone");
        assert!(app.view == View::Query && app.pending.is_none());
        assert!(app.changes.is_empty() && parked(&app, customers));

        observer
            .execute_batch("ALTER TABLE clients RENAME TO customers")
            .unwrap();
        app.error = None;
        app.activate_table_tab_id(customers);
        assert!(
            matches!(app.pending, Some(Pending::Table)),
            "its rows are asked for again"
        );
        settle(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(app.table.rows.len(), 2);
        assert_eq!(app.changes, staged);
    }

    /// Sound: a save in flight still holds its tab on screen, by every way to an
    /// editor, and its reply clears the changes that were sent.
    #[test]
    fn recheck_no_editor_is_shown_while_a_save_is_prepared_or_applied() {
        let (ctx, _file, observer, mut app) = store();
        let library = tempfile::tempdir().unwrap();
        app.prefs.query_directory = Some(library.path().to_owned());
        app.prefs.favorites = vec!["SELECT 'Atlas'".into()];
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        app.confirm_changes_for_test();
        assert!(app.saving(), "the plan is being prepared");
        app.show_query();
        app.new_tab();
        let mut time = 0.0;
        library_click(&ctx, &mut app, &mut time, "Recovered unsaved queries", 1);
        library_click(&ctx, &mut app, &mut time, "Recovered query 1", 2);
        assert!(app.view != View::Query);
        assert_eq!(app.changes.len(), 1);
        assert!(!parked(&app, customers));
        settle(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme Ltd");
        assert!(!app.has_pending_edits());
    }

    /// A structure-details reply caches the selection on screen with the loaded
    /// tab. Under an editor that selection is the editor's. Selection only, and the
    /// same before the fix for a tab with nothing staged: the fix lets it happen to
    /// a tab that has changes.
    #[test]
    fn recheck_table_details_that_arrive_under_an_editor_do_not_give_the_tab_the_editors_selection()
    {
        let (_ctx, _file, _observer, mut app) = store();
        stage(&mut app, 0, "name", "Acme Ltd");
        let customers = app.active_table_tab.unwrap();
        // As the Indexes view asks for them.
        app.dispatch(Command::TableDetails("customers".into()), Pending::Export);
        assert!(app.pending.is_some());
        app.show_query();
        assert!(app.view == View::Query && parked(&app, customers));
        // A row of the editor's result is clicked meanwhile.
        app.selected = Some(1);
        settle(&mut app);
        app.activate_table_tab_id(customers);
        settle(&mut app);
        assert_eq!(
            app.selected, None,
            "the row selected in the editor is selected in the table tab"
        );
    }

    /// Fix 505229c: `resume_tab_edits` now replaces the history on screen whenever
    /// nothing is staged. Closing the last SQL editor from the strip calls it with
    /// the table tab already on screen, and that tab's own undo history is gone: a
    /// discard can no longer be undone, an undone change no longer redone.
    #[test]
    fn recheck_closing_the_last_editor_from_a_table_tab_keeps_that_tabs_undo_history() {
        let mut app = app();
        app.pending = None;
        let first = loaded(&mut app, "first");
        app.new_tab();
        app.activate_table_tab_id(first);
        assert!(app.view != View::Query);
        insert(&mut app, 100);
        app.discard_changes();
        assert!(app.changes.is_empty() && !app.change_history.is_empty());

        // The editor's tab in the strip, closed with its close control.
        let editor = app.tabs.iter().position(|tab| tab.open).unwrap();
        app.close_tab(editor);
        assert!(app.view != View::Query);
        assert_eq!(app.active_table_tab, Some(first));
        undo(&mut app);
        assert!(
            matches!(app.changes.as_slice(), [Change::InsertRow { id: 100, .. }]),
            "the tab on screen lost its undo history to the editor that closed"
        );
    }

    /// Fix c36c711: "untouched" is read from the row's fields. A column that was
    /// staged, opened again with its pencil and left with the name erased reads as
    /// untouched, and leaving the tab drops it with nothing said. Before, the tab
    /// stayed with "Enter a column name and data type."
    #[test]
    fn recheck_a_staged_column_reopened_and_left_unnamed_is_not_dropped_in_silence() {
        let (_ctx, _file, _observer, mut app) = store();
        let customers = app.active_table_tab.unwrap();
        app.view = View::Structure;
        app.add_column = Some(ColumnDraft {
            name: "city".into(),
            ..ColumnDraft::new("customers".into())
        });
        assert!(app.finish_cell_edit());
        assert!(matches!(app.changes.as_slice(), [Change::AddColumn { .. }]));
        // The pencil on the pending column (sql_inline_column.rs): the staged change
        // becomes the row being edited.
        let Change::AddColumn { table, definition } = app.changes.remove(0) else {
            unreachable!()
        };
        app.record_changes();
        app.add_column = Some(ColumnDraft {
            name: definition.name,
            data_type: definition.data_type,
            ..ColumnDraft::new(table)
        });
        // The name is selected and deleted, to type another; then a table is clicked.
        app.add_column.as_mut().unwrap().name.clear();
        app.open_table("orders".into());
        settle(&mut app);
        let kept = app.browse.table == "customers"
            || app.navigation_confirmation.is_some()
            || parked(&app, customers);
        assert!(
            kept,
            "the tab was left and the column that had been staged is gone, unasked"
        );
    }

    fn history_key(ctx: &egui::Context, app: &mut Rustable, redo: bool) {
        let modifiers = if redo {
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::COMMAND
        };
        let _ = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
            |ctx| app.staged_history_shortcuts(ctx),
        );
    }

    /// Finding 3. Closing the tab on screen left its undo history on screen, so undo
    /// in the tab shown next brought the closed tab's change back there. Closing a
    /// tab now ends its history.
    #[test]
    fn review_undo_does_not_bring_back_the_changes_of_a_tab_that_was_closed() {
        let (ctx, _file, observer, mut app) = store();
        app.keep_table_tab("customers");
        let customers = app.active_table_tab.unwrap();
        show(&mut app, "orders");
        app.keep_table_tab("orders");
        let orders = app.active_table_tab.unwrap();
        app.activate_table_tab_id(customers);
        settle(&mut app);
        assert_eq!(app.browse.table, "customers");
        stage(&mut app, 0, "name", "Acme Ltd");
        app.discard_changes();
        assert!(!app.has_pending_edits());
        app.close_table_tab_id(customers);
        assert!(app.close_table_confirmation.is_none(), "nothing to ask");
        settle(&mut app);
        assert_eq!(app.active_table_tab, Some(orders));

        history_key(&ctx, &mut app, false);
        assert!(
            app.changes.is_empty(),
            "undo in the orders tab staged the closed customers tab's change: {:?}",
            app.changes
        );
        save(&mut app);
        assert_eq!(value(&observer, CUSTOMER_1), "Acme");
    }

    /// Second review: a model of which tab owns which staged change, checked after
    /// every step of random navigation against a SQLite file. After each step: the
    /// counter equals the tabs that hold changes, no change is staged twice, no tab's
    /// change is on screen with another tab or with a SQL editor or parked in another
    /// tab, nothing leaves without a discard, a save or an answered prompt, the
    /// window's close prompt agrees with what is staged, and the database holds
    /// exactly the rows that were saved, once each.
    ///
    /// Ignored: they are slow and they explore. Run one with
    /// `cargo test --lib review_model -- --ignored`.
    /// `PROBE_FROM`/`PROBE_TO` choose the seeds of the extended run. `PROBE_PENDING`
    /// lets a recovered query be opened while a request runs (finding 1),
    /// `PROBE_EDITOR` also places the changes staged in a SQL editor (finding 2 and
    /// the undo of a discarded change), and `PROBE_SKIP=ru` leaves those two out.
    mod review_model {
        use super::*;
        use std::collections::{HashMap, HashSet};

        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        enum Owner {
            Tab(u64),
            Editor,
            /// Its tab was closed: the model no longer places it.
            Gone,
        }

        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> u64 {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                self.0
            }
            fn below(&mut self, n: usize) -> usize {
                (self.next() % n as u64) as usize
            }
        }

        fn tag_of(change: &Change) -> Option<String> {
            match change {
                Change::InsertRow { fields, .. } => {
                    fields.iter().find_map(|(name, value)| match value {
                        Value::Text(text) if name == "tag" => Some(text.clone()),
                        _ => None,
                    })
                }
                Change::Cell {
                    value: Value::Text(text),
                    ..
                } if text.starts_with("row") => Some(text.clone()),
                _ => None,
            }
        }

        struct Snapshot {
            screen: Vec<String>,
            parked: Vec<(u64, Vec<String>)>,
            on_screen: Option<u64>,
        }
        impl Snapshot {
            fn union(&self) -> HashSet<String> {
                self.screen
                    .iter()
                    .chain(self.parked.iter().flat_map(|(_, tags)| tags))
                    .cloned()
                    .collect()
            }
        }

        struct Probe {
            ctx: egui::Context,
            _file: tempfile::NamedTempFile,
            observer: rusqlite::Connection,
            app: Rustable,
            owner: HashMap<String, Owner>,
            saved: Vec<String>,
            next_tag: usize,
            trace: Vec<String>,
            seed: u64,
            relaxed: bool,
            drafts: HashSet<String>,
            table_of: HashMap<String, String>,
            reconnecting: bool,
            dropped: bool,
            extended: bool,
            pending_routes: bool,
            editor_strict: bool,
            skip: String,
        }

        const TABLES: usize = 4;

        impl Probe {
            fn new(seed: u64, relaxed: bool) -> Self {
                let file = tempfile::NamedTempFile::new().unwrap();
                let observer = rusqlite::Connection::open(file.path()).unwrap();
                for table in 0..TABLES {
                    observer
                        .execute_batch(&format!(
                            "CREATE TABLE t{table}(id INTEGER PRIMARY KEY, tag TEXT);
                             INSERT INTO t{table}(tag) VALUES ('Acme'), ('Apex'), ('Atlas'), ('Borealis'),
                             ('Cobalt'), ('Delta'), ('Ember'), ('Fjord');"
                        ))
                        .unwrap();
                }
                let ctx = egui::Context::default();
                let mut app = Rustable::with_initial_connection(
                    &ctx,
                    Preferences::default(),
                    Command::Open(Some(file.path().into())),
                    None,
                );
                settle(&mut app);
                app.safe = false;
                Self {
                    ctx,
                    _file: file,
                    observer,
                    app,
                    owner: HashMap::new(),
                    saved: Vec::new(),
                    next_tag: 0,
                    trace: Vec::new(),
                    seed,
                    relaxed,
                    drafts: HashSet::new(),
                    table_of: HashMap::new(),
                    reconnecting: false,
                    dropped: false,
                    extended: false,
                    pending_routes: std::env::var("PROBE_PENDING").is_ok(),
                    editor_strict: std::env::var("PROBE_EDITOR").is_ok(),
                    skip: std::env::var("PROBE_SKIP").unwrap_or_default(),
                }
            }

            fn snapshot(&self) -> Snapshot {
                Snapshot {
                    screen: self.app.changes.iter().filter_map(tag_of).collect(),
                    parked: self
                        .app
                        .table_tabs
                        .iter()
                        .map(|tab| {
                            (
                                tab.id,
                                tab.edits.changes.iter().filter_map(tag_of).collect(),
                            )
                        })
                        .collect(),
                    on_screen: self.app.table_tab_on_screen(),
                }
            }

            fn fail(&self, what: String) -> ! {
                let from = self.trace.len().saturating_sub(60);
                panic!(
                    "seed {}: {what}\nlast actions:\n  {}",
                    self.seed,
                    self.trace[from..].join("\n  ")
                );
            }

            /// `lost` is what the step may take away; `gained` says it may bring
            /// staged rows back (undo, redo) or add one.
            fn check(&mut self, before: &Snapshot, lost: &HashSet<String>, gained: bool) {
                let after = self.snapshot();
                let counted = self
                    .app
                    .table_tabs
                    .iter()
                    .filter(|tab| tab.has_parked_edits())
                    .count();
                if self.app.parked_edits != counted {
                    self.fail(format!(
                        "counter {} but {counted} tabs hold changes",
                        self.app.parked_edits
                    ));
                }
                let mut seen = HashSet::new();
                for tag in after
                    .screen
                    .iter()
                    .chain(after.parked.iter().flat_map(|(_, tags)| tags))
                {
                    if !seen.insert(tag.clone()) {
                        self.fail(format!("{tag} is staged twice"));
                    }
                }
                for tag in &after.screen {
                    match (self.owner[tag], after.on_screen) {
                        (Owner::Gone, _) => {}
                        (Owner::Editor, None) => {}
                        (Owner::Editor, Some(shown)) if !self.editor_strict => {
                            let _ = shown;
                        }
                        (Owner::Editor, Some(shown)) => self.fail(format!(
                            "{tag} of the editor is on screen with table tab {shown}"
                        )),
                        (Owner::Tab(owner), Some(shown)) if owner == shown => {}
                        (Owner::Tab(owner), shown) => self.fail(format!(
                            "{tag} of tab {owner} is on screen with {shown:?} (view query: {})",
                            self.app.view == View::Query
                        )),
                    }
                }
                for (tab, tags) in &after.parked {
                    for tag in tags {
                        match self.owner[tag] {
                            Owner::Gone => {}
                            Owner::Editor if !self.editor_strict => {}
                            Owner::Editor => {
                                self.fail(format!("{tag} of the editor is parked in tab {tab}"))
                            }
                            Owner::Tab(owner) if owner == *tab => {}
                            Owner::Tab(owner) => {
                                self.fail(format!("{tag} of tab {owner} is parked in tab {tab}"))
                            }
                        }
                    }
                }
                let (was, is) = (before.union(), after.union());
                for tag in was.difference(&is) {
                    if !lost.contains(tag) {
                        self.fail(format!("{tag} was dropped and nothing asked"));
                    }
                }
                for tag in is.difference(&was) {
                    if !gained && !self.drafts.remove(tag) {
                        self.fail(format!("{tag} came back from nowhere"));
                    }
                }
                if !is.is_empty() && !self.app.has_pending_edits() {
                    self.fail("changes are staged and the window would close unasked".into());
                }
                if is.is_empty()
                    && self.app.has_pending_edits()
                    && self.app.edit.is_none()
                    && self.app.add_column.is_none()
                    && self.app.create_table.is_none()
                    && !self.app.inline_rename_changed()
                {
                    self.fail("nothing is staged and the window would still ask".into());
                }
                if self.skip.contains('u') {
                    // Undo may bring a discarded editor change back wherever it is pressed.
                    for tag in was.difference(&is) {
                        if self.owner[tag] == Owner::Editor {
                            self.owner.insert(tag.clone(), Owner::Gone);
                        }
                    }
                }
                // A tab that is gone no longer owns anything the model can place.
                if self.relaxed {
                    let tabs: HashSet<u64> = self.app.table_tabs.iter().map(|tab| tab.id).collect();
                    for owner in self.owner.values_mut() {
                        if matches!(owner, Owner::Tab(id) if !tabs.contains(id)) {
                            *owner = Owner::Gone;
                        }
                    }
                }
            }

            fn database(&self) -> Vec<String> {
                let mut tags = Vec::new();
                for table in 0..TABLES - usize::from(self.dropped) {
                    let mut statement = self
                        .observer
                        .prepare(&format!("SELECT tag FROM t{table} WHERE tag LIKE 'row%'"))
                        .unwrap();
                    let rows = statement
                        .query_map([], |row| row.get::<_, String>(0))
                        .unwrap();
                    tags.extend(rows.map(Result::unwrap));
                }
                tags.sort();
                tags
            }

            fn answer(&mut self, rng: &mut Rng) {
                for _ in 0..4 {
                    if self.app.navigation_confirmation.is_some() {
                        let discard = rng.below(2) == 0;
                        let before = self.snapshot();
                        self.trace
                            .push(format!("answer navigation discard={discard}"));
                        self.app.resolve_navigation(discard);
                        if rng.below(8) != 0 {
                            settle(&mut self.app);
                        }
                        let lost = if discard && std::mem::take(&mut self.reconnecting) {
                            before.union()
                        } else if discard {
                            before.screen.iter().cloned().collect()
                        } else {
                            HashSet::new()
                        };
                        self.reconnecting = false;
                        self.check(&before, &lost, false);
                        if discard && self.skip.contains('u') {
                            // Undo may bring a discarded change back wherever it is pressed.
                            let left = self.snapshot().union();
                            for tag in before.union().difference(&left) {
                                self.owner.insert(tag.clone(), Owner::Gone);
                            }
                        }
                    } else if let Some(id) = self.app.close_table_confirmation {
                        let discard = rng.below(2) == 0;
                        let before = self.snapshot();
                        self.trace
                            .push(format!("answer close of tab {id} discard={discard}"));
                        self.app.resolve_table_close(id, discard);
                        if rng.below(8) != 0 {
                            settle(&mut self.app);
                        }
                        let mut lost = HashSet::new();
                        if discard {
                            if before.on_screen == Some(id) {
                                lost.extend(before.screen.iter().cloned());
                            }
                            for (tab, tags) in &before.parked {
                                if *tab == id {
                                    lost.extend(tags.iter().cloned());
                                }
                            }
                        }
                        self.check(&before, &lost, false);
                    } else {
                        break;
                    }
                }
            }

            fn step(&mut self, rng: &mut Rng) {
                let before = self.snapshot();
                let mut lost = HashSet::new();
                let mut gained = false;
                let mut settle_after = rng.below(8) != 0;
                let table_ids: Vec<u64> = self.app.table_tabs.iter().map(|tab| tab.id).collect();
                let action = rng.below(if self.extended { 31 } else { 24 });
                let name = match action {
                    0..=2 => {
                        let table = rng.below(TABLES);
                        self.app.open_table(format!("t{table}"));
                        format!("open table t{table}")
                    }
                    3..=5 if !table_ids.is_empty() => {
                        let id = table_ids[rng.below(table_ids.len())];
                        self.app.activate_table_tab_id(id);
                        format!("show tab {id}")
                    }
                    6..=9 => {
                        if self.app.pending.is_some() {
                            settle(&mut self.app);
                        }
                        let tag = format!("row{}", self.next_tag);
                        self.next_tag += 1;
                        let (table, owner) = match self.app.table_tab_on_screen() {
                            Some(id) if !self.app.browse.table.is_empty() => {
                                (self.app.browse.table.clone(), Owner::Tab(id))
                            }
                            _ if self.app.view == View::Query => {
                                (format!("t{}", rng.below(TABLES)), Owner::Editor)
                            }
                            _ => return,
                        };
                        self.app.changes.push(Change::InsertRow {
                            id: 1000 + self.next_tag as u64,
                            table: table.clone(),
                            fields: vec![("tag".into(), Value::Text(tag.clone()))],
                        });
                        self.app.record_changes();
                        self.owner.insert(tag.clone(), owner);
                        self.table_of.insert(tag.clone(), table.clone());
                        gained = true;
                        format!("stage {tag} into {table} as {owner:?}")
                    }
                    10 => {
                        self.app.new_tab();
                        "new editor".into()
                    }
                    11 => {
                        self.app.show_query();
                        "show editor".into()
                    }
                    12 if !self.app.tabs.is_empty() => {
                        let index = rng.below(self.app.tabs.len());
                        self.app.activate_query(index);
                        format!("show editor {index}")
                    }
                    13 if !self.app.tabs.is_empty() => {
                        let index = rng.below(self.app.tabs.len());
                        self.app.close_tab(index);
                        format!("close editor {index}")
                    }
                    14 if !table_ids.is_empty() => {
                        let id = table_ids[rng.below(table_ids.len())];
                        self.app.close_table_tab_id(id);
                        format!("close tab {id}")
                    }
                    15 => {
                        let ctx = self.ctx.clone();
                        self.app.close_active_tab_or_window(&ctx);
                        "close the tab on screen".into()
                    }
                    16 => {
                        if self.app.pending.is_none() {
                            lost.extend(before.screen.iter().cloned());
                        }
                        self.app.discard_changes();
                        "discard".into()
                    }
                    17 | 18 => {
                        let redo = action == 18;
                        lost.extend(before.screen.iter().cloned());
                        gained = true;
                        let modifiers = if redo {
                            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT
                        } else {
                            egui::Modifiers::COMMAND
                        };
                        let app = &mut self.app;
                        // Pressed and released: a second press with the key still
                        // down is a repeat, which the shortcut ignores.
                        let key = |pressed| egui::Event::Key {
                            key: egui::Key::Z,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        };
                        let _ = self.ctx.run(
                            egui::RawInput {
                                events: vec![key(true), key(false)],
                                ..Default::default()
                            },
                            |ctx| app.staged_history_shortcuts(ctx),
                        );
                        if redo { "redo".into() } else { "undo".into() }
                    }
                    19 => {
                        settle(&mut self.app);
                        let mut staged: Vec<String> =
                            self.app.changes.iter().filter_map(tag_of).collect();
                        if let Some(edit) = &self.app.edit {
                            staged.extend(self.drafts.get(&edit.text).cloned());
                        }
                        self.app.error = None;
                        self.app.confirm_changes_for_test();
                        settle(&mut self.app);
                        settle_after = true;
                        let written = self.database();
                        let still = self.snapshot().union();
                        for tag in &staged {
                            if written.contains(tag) && !self.saved.contains(tag) {
                                if still.contains(tag) {
                                    self.fail(format!("{tag} was written and is still staged"));
                                }
                                self.drafts.remove(tag);
                                self.saved.push(tag.clone());
                            }
                        }
                        lost.extend(staged.iter().cloned());
                        self.saved.sort();
                        format!("save {staged:?} error={:?}", self.app.error)
                    }
                    20 => {
                        self.app.navigate_workspace_tab(rng.below(2) == 0);
                        "next or previous tab".into()
                    }
                    21 if self.skip.contains('r')
                        && self.app.view == View::Query
                        && !self.app.changes.is_empty() =>
                    {
                        return;
                    }
                    21 => {
                        let table = rng.below(TABLES);
                        let key = db::foreign_keys::ForeignKey {
                            name: "link".into(),
                            schema: None,
                            table: format!("t{table}"),
                            columns: vec!["id".into()],
                            referenced_columns: vec!["id".into()],
                        };
                        self.app
                            .follow_foreign_key(&key, &["id".into()], &[Value::Integer(1)]);
                        format!("follow a relationship to t{table}")
                    }
                    22 => {
                        if rng.below(2) == 0 {
                            self.app.refresh_current_view();
                            "refresh view".into()
                        } else {
                            self.app.refresh_schema();
                            "refresh schema".into()
                        }
                    }
                    24 | 25 if self.app.pending.is_some() && !self.pending_routes => {
                        return;
                    }
                    // As the history window and the sidebar's recovered queries do it
                    // since the fix: through `activate_query`.
                    24 => {
                        let index = self.app.tab;
                        self.app.activate_query(index);
                        "history window puts its query in the editor".into()
                    }
                    25 => {
                        self.app.tabs.push(QueryTab::new("SELECT 1".into()));
                        self.app.activate_query(self.app.tabs.len() - 1);
                        "query library opens a saved query".into()
                    }
                    26 | 27 => {
                        if self.app.pending.is_some() {
                            settle(&mut self.app);
                        }
                        let Some(id) = self.app.table_tab_on_screen() else {
                            return;
                        };
                        if self.app.view != View::Data
                            || !self.app.table_loaded
                            || self.app.edit.is_some()
                            || self.app.table.columns.len() != 2
                        {
                            return;
                        }
                        let table = self.app.browse.table.clone();
                        let Some(row) = self.app.table.rows.iter().position(|row| {
                            !matches!(&row[1], Value::Text(text) if text.starts_with("row"))
                                && !self.app.changes.iter().any(|change| {
                                    matches!(change, Change::Cell { original, table: of, .. } if original == row && *of == table)
                                })
                        }) else {
                            return;
                        };
                        let tag = format!("row{}", self.next_tag);
                        self.next_tag += 1;
                        self.owner.insert(tag.clone(), Owner::Tab(id));
                        self.table_of.insert(tag.clone(), table.clone());
                        self.app.edit = Some(draft(&self.app, row, "tag", &tag));
                        if action == 26 {
                            if !self.app.finish_cell_edit() {
                                self.fail(format!("could not stage: {:?}", self.app.error));
                            }
                            gained = true;
                            format!("type {tag} into row {row} of {table} as Tab({id})")
                        } else {
                            self.drafts.insert(tag.clone());
                            format!("leave {tag} typed in row {row} of {table} as Tab({id})")
                        }
                    }
                    28 => {
                        if rng.below(4) != 0 {
                            return;
                        }
                        settle(&mut self.app);
                        let path = self._file.path().to_path_buf();
                        self.reconnecting = true;
                        self.app
                            .dispatch(Command::Open(Some(path)), Pending::Connect(None));
                        if self.app.navigation_confirmation.is_none() {
                            self.reconnecting = false;
                            settle(&mut self.app);
                            self.app.safe = false;
                        }
                        "reconnect".into()
                    }
                    29 => {
                        if self.dropped || rng.below(6) != 0 {
                            return;
                        }
                        self.observer.execute_batch("DROP TABLE t3").unwrap();
                        self.dropped = true;
                        self.saved.retain(|tag| {
                            !self.table_of.get(tag).is_some_and(|table| table == "t3")
                        });
                        "t3 is dropped elsewhere".into()
                    }
                    _ => {
                        if self.app.view != View::Query {
                            let view = if self.app.view == View::Data {
                                View::Structure
                            } else {
                                View::Data
                            };
                            self.app.change_table_view(view);
                            "switch data and structure".into()
                        } else {
                            return;
                        }
                    }
                };
                self.trace.push(format!(
                    "{name} -> view query={} on screen={:?} pending={}",
                    self.app.view == View::Query,
                    self.app.table_tab_on_screen(),
                    self.app.pending.is_some()
                ));
                if settle_after {
                    settle(&mut self.app);
                }
                self.check(&before, &lost, gained);
                self.answer(rng);
                // The frame that follows.
                let before = self.snapshot();
                self.app.remember_table_tab();
                self.trace.push("frame".into());
                self.check(&before, &HashSet::new(), false);
                if self.app.pending.is_none() {
                    let database = self.database();
                    if database != self.saved {
                        self.fail(format!(
                            "the database holds {database:?}, saved were {:?}",
                            self.saved
                        ));
                    }
                }
            }
        }

        fn run(seeds: std::ops::Range<u64>, relaxed: bool) {
            run_with(seeds, relaxed, false);
        }

        fn run_with(seeds: std::ops::Range<u64>, relaxed: bool, extended: bool) {
            for seed in seeds {
                let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
                let mut probe = Probe::new(seed, relaxed);
                probe.extended = extended;
                for _ in 0..250 {
                    probe.step(&mut rng);
                }
            }
        }

        /// Failed at seed 98 on finding 3 (a closed tab's history undone elsewhere)
        /// until closing a tab ended its undo history.
        #[test]
        #[ignore = "exploration"]
        fn random_navigation_strict() {
            run(1..200, false);
        }

        /// Passes: with a closed tab's changes left out, tabs keep their own.
        #[test]
        #[ignore = "exploration"]
        fn random_navigation_relaxed() {
            run(1..400, true);
        }

        /// Adds typed cells, cells left open, the sidebar's recovered queries, a
        /// reconnect and a table dropped elsewhere. Passes as it is.
        #[test]
        #[ignore = "exploration"]
        fn random_navigation_extended() {
            let from: u64 = std::env::var("PROBE_FROM")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let to: u64 = std::env::var("PROBE_TO")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(300);
            run_with(from..to, true, true);
        }

        /// Re-check of the fixes: every rule at once. A closed tab's changes never
        /// come back, the changes staged in a SQL editor are placed too, and an
        /// editor is shown while a request runs. Nothing is left out.
        #[test]
        #[ignore = "exploration"]
        fn random_navigation_with_every_rule() {
            let from: u64 = std::env::var("PROBE_FROM")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let to: u64 = std::env::var("PROBE_TO")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(400);
            for seed in from..to {
                let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
                let mut probe = Probe::new(seed, false);
                probe.extended = true;
                probe.pending_routes = true;
                probe.editor_strict = true;
                probe.skip = String::new();
                for _ in 0..250 {
                    probe.step(&mut rng);
                }
            }
        }
    }
}
