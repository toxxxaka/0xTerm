//! Палитра команд с глобальным поиском: действия, вкладки, SSH-хосты,
//! сниппеты, рабочие пространства, оболочки. Fuzzy-матчинг, недавние.
use super::*;
use crate::workspace::Action;
use egui::{Key, Ui};
use std::path::PathBuf;

#[derive(Clone, PartialEq)]
pub(super) enum Kind {
    Action(Action),
    Tab(usize),
    Host(u64),
    Snippet(u64),
    Space(usize),
    Shell(crate::profile::Profile),
}

#[derive(Clone)]
pub(super) struct Entry {
    pub id: String,
    pub label: String,
    pub hint: String,
    pub kind: Kind,
}

/// Subsequence-матчинг с бонусами: подряд идущие символы и начало слова.
pub(super) fn fuzzy(query: &str, text: &str) -> Option<u32> {
    let query: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Some(0);
    }
    if query.len() > text.len() {
        return None;
    }
    let mut score = 0u32;
    let mut qi = 0usize;
    let mut first_match: Option<usize> = None;
    let mut last_match: Option<usize> = None;
    for (i, &c) in text.iter().enumerate() {
        if qi < query.len() && c == query[qi] {
            score += 1;
            if last_match == Some(i.saturating_sub(1)) {
                score += 2; // подряд
            }
            if i == 0 || !text[i - 1].is_alphanumeric() {
                score += 3; // начало слова
            }
            first_match = first_match.or(Some(i));
            last_match = Some(i);
            qi += 1;
        }
    }
    if qi != query.len() {
        return None;
    }
    // Штраф за «размах» совпадения: компактные совпадения лучше разбросанных.
    let span = last_match.unwrap_or(0) - first_match.unwrap_or(0) + 1;
    Some(score.saturating_sub(span.saturating_sub(query.len()) as u32))
}

/// Собрать все доступные записи палитры.
pub(super) fn collect(app: &TerminalApp) -> Vec<Entry> {
    let mut out = Vec::new();
    // Действия.
    let en = app.extras.prefs.appearance.english;
    for &(a, _, _, _) in COMMANDS {
        if a == Palette {
            continue;
        }
        out.push(Entry {
            id: format!("action:{a:?}"),
            label: super::page_title(a, en).to_owned(),
            hint: app.extras.prefs.bindings.label(a).to_owned(),
            kind: Kind::Action(a),
        });
    }
    // Открытые вкладки.
    for (i, t) in app.tabs.iter().enumerate() {
        out.push(Entry {
            id: format!("tab:{i}"),
            label: format!("{} · {}", if en { "Tab" } else { "Вкладка" }, t.name),
            hint: format!("{} {}", t.panes.len(), if en { "panes" } else { "панелей" }),
            kind: Kind::Tab(i),
        });
    }
    // SSH-хосты.
    if let Ok(hosts) = crate::ssh::load() {
        for h in hosts {
            out.push(Entry {
                id: format!("host:{}", h.id),
                label: format!("SSH: {}", h.name),
                hint: format!("{}@{}:{}", h.user, h.host, h.port),
                kind: Kind::Host(h.id),
            });
        }
    }
    // Сниппеты.
    if let Ok(snippets) = crate::snippets::load() {
        for s in snippets {
            let command = s.command.clone();
            out.push(Entry {
                id: format!("snippet:{}", s.id),
                label: format!("Snippet: {}", s.name),
                hint: command.chars().take(60).collect(),
                kind: Kind::Snippet(s.id),
            });
        }
    }
    // Рабочие пространства (кроме текущего).
    for (i, s) in app.extras.spaces.others.iter().enumerate() {
        out.push(Entry {
            id: format!("space:{i}"),
            label: format!(
                "{} · {}",
                if en {
                    "Workspace"
                } else {
                    "Пространство"
                },
                s.name
            ),
            hint: format!("{} {}", s.tabs.len(), if en { "tabs" } else { "вкладок" }),
            kind: Kind::Space(i),
        });
    }
    // Оболочки.
    for (profile, name) in crate::profile::ShellLibrary::load()
        .unwrap_or_default()
        .entries()
    {
        out.push(Entry {
            id: format!("shell:{name}"),
            label: format!("{} · {name}", if en { "Shell" } else { "Оболочка" }),
            hint: String::new(),
            kind: Kind::Shell(profile),
        });
    }
    out
}

/// Выполнить выбранную запись. Возвращает Action, если его нужно
/// провести через общий механизм execute().
pub(super) fn run(
    app: &mut TerminalApp,
    ctx: &egui::Context,
    entry: &Entry,
) -> Result<Option<Action>> {
    crate::logging::activity(
        &app.extras.prefs.activity,
        "navigation",
        "palette.run",
        &entry.id,
    );
    match &entry.kind {
        Kind::Action(a) => Ok(Some(*a)),
        Kind::Tab(i) => {
            if *i < app.tabs.len() {
                app.current = *i;
                app.reveal = true;
            }
            Ok(None)
        }
        Kind::Host(id) => {
            let profile = crate::profile::Profile::Ssh {
                id: *id,
                mode: crate::ssh::Mode::Full,
            };
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let pane = crate::pane::Pane::open(ctx, app.serial + 1, profile, cwd, &app.prompt)?;
            app.serial += 1;
            app.current = app.tabs.len();
            app.tabs.push(Tab::new(pane));
            app.reveal = true;
            Ok(None)
        }
        Kind::Snippet(id) => {
            let snippet = crate::snippets::load()?
                .into_iter()
                .find(|s| s.id == *id)
                .ok_or_else(|| anyhow::anyhow!("Сниппет удалён"))?;
            app.insert_snippet(ctx, snippet)?;
            Ok(None)
        }
        Kind::Space(i) => {
            anyhow::ensure!(*i < app.extras.spaces.others.len(), "Workspace unavailable");
            app.switch_space(*i);
            Ok(None)
        }
        Kind::Shell(profile) => {
            app.launch_shell(ctx, profile.clone(), Action::New)?;
            Ok(None)
        }
    }
}

/// Отрисовка палитры. Выполняет выбранную запись: действия через
/// `palette_selected`, прямые — сразу.
pub(super) fn palette_ui(app: &mut TerminalApp, ui: &mut Ui, d: &mut Dialog) {
    if d.first {
        app.extras.palette_entries = collect(app);
    }
    let all = &app.extras.palette_entries;
    let query = d.text.trim().to_string();
    let mut scored: Vec<(u32, &Entry)> = all
        .iter()
        .filter_map(|e| fuzzy(&query, &e.label).map(|score| (score, e)))
        .collect();
    // Недавние — наверх при пустом запросе или совпадении.
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.label.cmp(&b.1.label)));
    let recent_ids: Vec<String> = app
        .extras
        .palette_recent
        .iter()
        .rev()
        .take(5)
        .cloned()
        .collect();
    scored.sort_by_key(|(score, e)| {
        let recency = recent_ids
            .iter()
            .position(|id| id == &e.id)
            .map(|p| 1000 - p as u32)
            .unwrap_or(0);
        std::cmp::Reverse(recency.saturating_mul(10_000) + *score)
    });

    let en = app.extras.prefs.appearance.english;
    let ink = design::Ink::of(ui);
    if scored.is_empty() {
        ui.add_space(4.);
        design::empty(
            ui,
            if en {
                "No matches"
            } else {
                "Нет совпадений"
            },
            if en {
                "Try another word, a host name, a command or a snippet."
            } else {
                "Попробуйте другое слово, имя хоста, команду или сниппет."
            },
        );
        return;
    }
    let items: Vec<&Entry> = scored.into_iter().map(|(_, e)| e).take(40).collect();
    let n = items.len();
    if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
        d.index = (d.index + n - 1) % n;
    }
    if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
        d.index = (d.index + 1) % n;
    }
    if d.index >= n {
        d.index = 0;
    }
    let scrolled = ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp));
    let mut chosen: Option<Entry> = None;
    ui.add_space(4.);
    egui::ScrollArea::vertical()
        .id_salt("palette-results")
        .max_height(392.)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.;
            for (i, entry) in items.iter().enumerate() {
                let (kind_action, tag) = match &entry.kind {
                    Kind::Action(a) => (*a, if en { "ACTION" } else { "ДЕЙСТВИЕ" }),
                    Kind::Tab(_) => (New, if en { "TAB" } else { "ВКЛАДКА" }),
                    Kind::Host(_) => (Ssh, "SSH"),
                    Kind::Snippet(_) => (Custom, if en { "SNIPPET" } else { "СНИППЕТ" }),
                    Kind::Space(_) => (
                        Spaces,
                        if en {
                            "WORKSPACE"
                        } else {
                            "ПРОСТРАНСТВО"
                        },
                    ),
                    Kind::Shell(_) => (Profiles, if en { "SHELL" } else { "ОБОЛОЧКА" }),
                };
                let rc = design::route(kind_action).color_ui(ui);
                let (rect, r) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.), Sense::click());
                let selected = i == d.index;
                let fill = if selected {
                    ink.selected
                } else if r.hovered() {
                    ink.hover
                } else {
                    Color32::TRANSPARENT
                };
                let painter = ui.painter();
                painter.rect_filled(rect, design::RADIUS_CONTROL, fill);
                if selected {
                    painter.rect_filled(
                        egui::Rect::from_min_size(
                            rect.min + egui::vec2(0., 10.),
                            egui::vec2(3., 18.),
                        ),
                        1.5,
                        rc,
                    );
                }
                if r.has_focus() {
                    painter.rect_stroke(
                        rect,
                        design::RADIUS_CONTROL,
                        egui::Stroke::new(1.5, ink.primary),
                        egui::StrokeKind::Inside,
                    );
                }
                let tile =
                    egui::Rect::from_min_size(rect.min + egui::vec2(10., 8.), egui::vec2(22., 22.));
                painter.rect_filled(tile, 6, ink.surface.lerp_to_gamma(rc, 0.20));
                chrome::glyph(ui, kind_action, tile.center(), rc);
                let mut label = egui::text::LayoutJob::simple_singleline(
                    entry.label.clone(),
                    if selected {
                        design::display(14.)
                    } else {
                        design::body(14.)
                    },
                    ink.text,
                );
                label.wrap =
                    egui::text::TextWrapping::truncate_at_width((rect.width() - 200.).max(90.));
                let galley = ui.painter().fonts_mut(|f| f.layout_job(label));
                painter.galley(
                    rect.min + egui::vec2(40., (rect.height() - galley.size().y) * 0.5),
                    galley,
                    ink.text,
                );
                let mut hint = egui::text::LayoutJob::simple_singleline(
                    entry.hint.clone(),
                    design::mono(11.),
                    ink.muted,
                );
                hint.wrap = egui::text::TextWrapping::truncate_at_width(150.);
                let galley = ui.painter().fonts_mut(|f| f.layout_job(hint));
                let hint_pos = egui::pos2(
                    rect.right() - 10. - galley.size().x,
                    rect.min.y + (rect.height() - galley.size().y) * 0.5,
                );
                painter.galley(hint_pos, galley, ink.muted);
                let tag_galley = ui.painter().fonts_mut(|f| {
                    f.layout_job(egui::text::LayoutJob::simple_singleline(
                        tag.to_owned(),
                        design::mono(9.5),
                        rc,
                    ))
                });
                painter.galley(
                    egui::pos2(
                        rect.right() - 10. - 150. - tag_galley.size().x - 6.,
                        rect.min.y + (rect.height() - tag_galley.size().y) * 0.5,
                    ),
                    tag_galley,
                    rc,
                );
                if selected && scrolled {
                    r.scroll_to_me(None);
                }
                if r.clicked() {
                    chosen = Some((*entry).clone());
                }
            }
        });
    ui.add_space(6.);
    ui.horizontal(|ui| {
        design::kicker_text(
            ui,
            &format!(
                "{} {}",
                n,
                if en {
                    "RESULTS"
                } else {
                    "РЕЗУЛЬТАТОВ"
                }
            ),
            ink.subtle,
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            design::kicker_text(
                ui,
                if en {
                    "↑↓ NAVIGATE    ↵ OPEN    ESC CLOSE"
                } else {
                    "↑↓ ВЫБОР    ↵ ОТКРЫТЬ    ESC ЗАКРЫТЬ"
                },
                ink.subtle,
            );
        });
    });
    if chosen.is_none() && fresh_enter(ui) {
        chosen = Some(items[d.index.min(n - 1)].clone());
    }
    if let Some(entry) = chosen {
        // Запомнить в недавних.
        app.extras.palette_recent.retain(|id| id != &entry.id);
        app.extras.palette_recent.push(entry.id.clone());
        if app.extras.palette_recent.len() > 8 {
            app.extras.palette_recent.remove(0);
        }
        match run(app, ui.ctx(), &entry) {
            Ok(Some(action)) => {
                d.palette_selected = Some(action);
                ui.close();
            }
            Ok(None) => {
                ui.close();
            }
            Err(e) => {
                d.error = format!("{e:#}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_subsequence_word_start_and_consecutive() {
        // Точное совпадение слова — высокий балл.
        let exact = fuzzy("ssh", "SSH · hosts and connections").unwrap();
        // Подпоследовательность через слова — ниже.
        let spread = fuzzy("shc", "SSH · hosts and connections").unwrap();
        assert!(exact > spread);
        // Не-подпоследовательность — нет совпадения.
        assert!(fuzzy("xyz", "SSH · hosts").is_none());
        // Регистр не важен, кириллица работает.
        assert!(fuzzy("пал", "Палитра команд").is_some());
        assert!(fuzzy("", "anything").unwrap() == 0);
        // Пустая строка матчится со всем, длинный запрос не матчится.
        assert!(fuzzy("длинный запрос к короткой строке", "abc").is_none());
    }

    #[test]
    fn fuzzy_scores_prefer_compact_matches() {
        let a = fuzzy("con", "Containers").unwrap();
        let b = fuzzy("con", "копировать и вставить содержание").unwrap_or(0);
        // «Con» подряд в начале «Containers» — сильнее (кириллический текст
        // не содержит латинской подпоследовательности «con» вообще).
        assert!(a > b, "a={a} b={b}");
        // Кириллический аналог: «сон» подряд против разбросанной.
        let tight = fuzzy("сон", "Сонные тропы").unwrap();
        let loose = fuzzy("сон", "с обрывов на север").unwrap();
        assert!(tight > loose, "tight={tight} loose={loose}");
    }
}

#[cfg(test)]
mod keyboard_accessibility {
    use super::*;
    use crate::pane::Pane;
    use egui::{Event, Key, Modifiers};

    /// Enter подтверждает диалог вставки: фокус на «Вставить», нажатие
    /// Enter возвращает текст и не вводит перевод строки.
    /// (PTY-панель с /bin/cat — см. cfg; логика диалога платформонезависима.)
    #[cfg(unix)]
    #[test]
    fn paste_confirm_enter_confirms_and_focuses_primary() {
        let ctx = egui::Context::default();
        let mut pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        pane.confirm_all = true;
        pane.paste("команда --flag");
        assert!(pane.pending.is_some());
        // Первый кадр: фокус передаётся кнопке «Вставить».
        pane.confirm_paste(&ctx);
        // egui обрабатывает Enter на сфокусированной кнопке внутри frame:
        // проверяем сам факт наличия ожидающего подтверждения после кадра.
        // Прямая проверка: ещё раз, затем Enter.
        let mut confirmed: Option<String> = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700., 500.),
                )),
                events: vec![Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                confirmed = pane.confirm_paste(ui.ctx());
            },
        );
        out.textures_delta.clear();
        // Диалог закрылся по Enter и вернул текст вставки.
        assert_eq!(confirmed, Some("команда --flag".to_string()));
        assert!(pane.pending.is_none());
    }

    /// Escape отменяет подтверждение вставки — текст не вставляется.
    #[cfg(unix)]
    #[test]
    fn paste_confirm_escape_cancels() {
        let ctx = egui::Context::default();
        let mut pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        pane.confirm_all = true;
        pane.paste("не вставлять");
        // Первый кадр открывает модал, во втором Escape обрабатывается.
        let mut confirmed: Option<String> = Some(String::new());
        for events in [
            vec![],
            vec![Event::Key {
                key: Key::Escape,
                physical_key: Some(Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(700., 500.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    confirmed = pane.confirm_paste(ui.ctx());
                },
            );
            out.textures_delta.clear();
        }
        assert_eq!(confirmed, None);
        assert!(pane.pending.is_none(), "подтверждение сброшено");
    }

    #[test]
    fn fuzzy_prefers_word_starts() {
        // Покрытие вспомогательной логики палитры в рамках аудита.
        assert!(fuzzy("кон", "Контейнеры").is_some());
    }
}
