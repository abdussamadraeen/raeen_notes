use crate::json_mini::Json;

/// Single source of truth for slash commands, palette actions, and note templates
/// shared identically across Windows and Android.
#[derive(Clone, Copy, Debug)]
pub struct SlashOptionSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct PaletteCommandSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

pub const SLASH_COMMANDS: &[SlashOptionSpec] = &[
    SlashOptionSpec { id: "h1", label: "Title Heading", hint: "Large" },
    SlashOptionSpec { id: "h2", label: "Section Heading", hint: "Medium" },
    SlashOptionSpec { id: "task", label: "Checklist Item", hint: "To-do" },
    SlashOptionSpec { id: "bullet", label: "Bullet List", hint: "List" },
    SlashOptionSpec { id: "num", label: "Numbered List", hint: "1. 2. 3." },
    SlashOptionSpec { id: "table", label: "Table (3×3)", hint: "Grid" },
    SlashOptionSpec { id: "quote", label: "Quote", hint: "Indent" },
    SlashOptionSpec { id: "highlight", label: "Highlight", hint: "==mark==" },
    SlashOptionSpec { id: "code", label: "Code Block", hint: "Monospace" },
    SlashOptionSpec { id: "callout", label: "Callout Box", hint: "Highlight" },
    SlashOptionSpec { id: "divider", label: "Divider Line", hint: "Separator" },
    SlashOptionSpec { id: "image", label: "Insert Photo…", hint: "Image" },
    SlashOptionSpec { id: "sketch", label: "Draw Sketch", hint: "Freehand" },
    SlashOptionSpec { id: "voice", label: "Voice Recording", hint: "Audio" },
    SlashOptionSpec { id: "meeting", label: "Meeting Notes Template", hint: "Template" },
    SlashOptionSpec { id: "brief", label: "Project Brief Template", hint: "Template" },
    SlashOptionSpec { id: "today", label: "Today's Date", hint: "Date" },
    SlashOptionSpec { id: "wikilink", label: "Link to Note", hint: "[[Note]]" },
];

pub const PALETTE_SPECS: &[PaletteCommandSpec] = &[
    PaletteCommandSpec { id: "vault_new", label: "New Note", shortcut: "Ctrl+N" },
    PaletteCommandSpec { id: "new_folder", label: "New Folder", shortcut: "Ctrl+Shift+F" },
    PaletteCommandSpec { id: "vault_toggle", label: "Show / Hide Folders Sidebar", shortcut: "Ctrl+\\" },
    PaletteCommandSpec { id: "vertical_tabs", label: "Toggle Vertical Tabs", shortcut: "Ctrl+Alt+V" },
    PaletteCommandSpec { id: "quick_capture", label: "Quick Note", shortcut: "Ctrl+Alt+Space" },
    PaletteCommandSpec { id: "insert_image", label: "Insert Photo…", shortcut: "" },
    PaletteCommandSpec { id: "insert_table", label: "Insert Table (3×3)", shortcut: "" },
    PaletteCommandSpec { id: "tpl_meeting", label: "Template: Meeting Notes", shortcut: "" },
    PaletteCommandSpec { id: "tpl_brief", label: "Template: Project Brief", shortcut: "" },
    PaletteCommandSpec { id: "open_sketch", label: "Draw Sketch", shortcut: "" },
    PaletteCommandSpec { id: "voice_toggle", label: "Start / Stop Voice Recording", shortcut: "" },
    PaletteCommandSpec { id: "export_pdf", label: "Export as PDF…", shortcut: "" },
    PaletteCommandSpec { id: "share_menu", label: "Share / Export Note", shortcut: "" },
    PaletteCommandSpec { id: "lock_note", label: "Lock / Unlock Note", shortcut: "" },
    PaletteCommandSpec { id: "clean_md", label: "Toggle Rich Clean / Markdown Source", shortcut: "Ctrl+Alt+M" },
    PaletteCommandSpec { id: "find", label: "Find in Note", shortcut: "Ctrl+F" },
    PaletteCommandSpec { id: "replace", label: "Find & Replace", shortcut: "Ctrl+H" },
    PaletteCommandSpec { id: "vault_tasks", label: "View Tasks", shortcut: "" },
    PaletteCommandSpec { id: "theme_paper", label: "Theme: Paper", shortcut: "" },
    PaletteCommandSpec { id: "theme_sepia", label: "Theme: Sepia", shortcut: "" },
    PaletteCommandSpec { id: "theme_mint", label: "Theme: Mint", shortcut: "" },
    PaletteCommandSpec { id: "theme_blush", label: "Theme: Sakura", shortcut: "" },
    PaletteCommandSpec { id: "theme_sandstone", label: "Theme: Sand", shortcut: "" },
    PaletteCommandSpec { id: "theme_graphite", label: "Theme: Graphite", shortcut: "" },
    PaletteCommandSpec { id: "theme_midnight", label: "Theme: Midnight", shortcut: "" },
    PaletteCommandSpec { id: "theme_everforest", label: "Theme: Forest", shortcut: "" },
    PaletteCommandSpec { id: "theme_rosepine", label: "Theme: Rose", shortcut: "" },
    PaletteCommandSpec { id: "theme_oled", label: "Theme: OLED", shortcut: "" },
    PaletteCommandSpec { id: "theme_cycle", label: "Switch Theme", shortcut: "Ctrl+Shift+T" },
];

pub const TABLE_TEMPLATE_3X3: &str =
    "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n| Item | Details | Status |\n";

pub fn meeting_template(date_iso: &str) -> String {
    format!(
        "# Meeting Notes — {date_iso}\n\n## Attendees\n- \n\n## Agenda\n1. \n\n## Action Items\n- [ ] \n"
    )
}

pub fn project_brief_template() -> String {
    "# Project Brief\n\n> [!NOTE] Executive Summary\n\n## Milestones\n| Milestone | Owner | Target |\n| --- | --- | --- |\n| Phase 1 |  |  |\n\n## Next Steps\n- [ ] \n".to_owned()
}

pub fn slash_expansion(id: &str, date_iso: &str) -> Option<String> {
    match id {
        "h1" => Some("# ".to_owned()),
        "h2" => Some("## ".to_owned()),
        "task" => Some("- [ ] ".to_owned()),
        "bullet" => Some("- ".to_owned()),
        "num" | "numbered" => Some("1. ".to_owned()),
        "table" => Some(TABLE_TEMPLATE_3X3.to_owned()),
        "quote" => Some("> ".to_owned()),
        "highlight" => Some("==highlight==".to_owned()),
        "code" => Some("```\n\n```".to_owned()),
        "callout" => Some("> [!NOTE] ".to_owned()),
        "divider" => Some("---\n".to_owned()),
        "meeting" | "tpl_meeting" => Some(meeting_template(date_iso)),
        "brief" | "tpl_brief" => Some(project_brief_template()),
        "today" => Some(date_iso.to_owned()),
        "wikilink" => Some("[[".to_owned()),
        _ => None,
    }
}

pub fn commands_registry_json() -> String {
    let slash_arr: Vec<Json> = SLASH_COMMANDS
        .iter()
        .map(|s| {
            let mut o = Json::obj();
            o.insert("id".to_owned(), Json::Str(s.id.to_owned()));
            o.insert("label".to_owned(), Json::Str(s.label.to_owned()));
            o.insert("hint".to_owned(), Json::Str(s.hint.to_owned()));
            Json::Obj(o)
        })
        .collect();
    let pal_arr: Vec<Json> = PALETTE_SPECS
        .iter()
        .map(|p| {
            let mut o = Json::obj();
            o.insert("id".to_owned(), Json::Str(p.id.to_owned()));
            o.insert("label".to_owned(), Json::Str(p.label.to_owned()));
            o.insert("shortcut".to_owned(), Json::Str(p.shortcut.to_owned()));
            Json::Obj(o)
        })
        .collect();
    let mut root = Json::obj();
    root.insert("slash".to_owned(), Json::Arr(slash_arr));
    root.insert("palette".to_owned(), Json::Arr(pal_arr));
    Json::Obj(root).to_json_string()
}
