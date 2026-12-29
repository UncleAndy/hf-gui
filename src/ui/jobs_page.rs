//! Jobs page: ps/run/inspect/logs/cancel/stats/hardware + scheduled jobs.

use gtk4::prelude::*;
use gtk4::{Box, Button, CheckButton, Entry, Label, Orientation, SpinButton};

pub struct JobsWidgets {
    pub namespace: Entry,
    pub job_id: Entry,
    pub image: Entry,
    pub command: Entry,
    pub env_file: Entry,
    pub secrets_file: Entry,
    pub flavor: Entry,
    pub timeout: Entry,
    pub schedule: Entry,
    pub tail: SpinButton,
    pub ps_btn: Button,
    pub run_btn: Button,
    pub inspect_btn: Button,
    pub logs_btn: Button,
    pub cancel_btn: Button,
    pub stats_btn: Button,
    pub hardware_btn: Button,
    pub sched_run_btn: Button,
    pub sched_ps_btn: Button,
    pub sched_inspect_btn: Button,
    pub sched_delete_btn: Button,
    pub sched_suspend_btn: Button,
    pub sched_resume_btn: Button,
    pub uv_script: Entry,
    pub uv_with: Entry,
    pub uv_python: Entry,
    pub uv_detach: CheckButton,
    pub uv_run_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, JobsWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Jobs"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let namespace = Entry::new();
    namespace.set_placeholder_text(Some("namespace (необязательно)"));
    row1.append(&namespace);
    let job_id = Entry::new();
    job_id.set_placeholder_text(Some("job id / scheduled id"));
    job_id.set_hexpand(true);
    row1.append(&job_id);
    let tail = SpinButton::new(
        Some(&gtk4::Adjustment::new(0.0, 0.0, 10000.0, 50.0, 100.0, 0.0)),
        50.0,
        0,
    );
    tail.set_tooltip_text(Some("tail строк (0 — не задавать)"));
    row1.append(&tail);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let ps_btn = Button::new();
    ps_btn.set_label("ps");
    row2.append(&ps_btn);
    let inspect_btn = Button::new();
    inspect_btn.set_label("inspect");
    row2.append(&inspect_btn);
    let logs_btn = Button::new();
    logs_btn.set_label("logs");
    row2.append(&logs_btn);
    let cancel_btn = Button::new();
    cancel_btn.set_label("cancel");
    cancel_btn.add_css_class("destructive-action");
    row2.append(&cancel_btn);
    let stats_btn = Button::new();
    stats_btn.set_label("stats");
    row2.append(&stats_btn);
    let hardware_btn = Button::new();
    hardware_btn.set_label("hardware");
    row2.append(&hardware_btn);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let image = Entry::new();
    image.set_placeholder_text(Some("образ, например python:3.12"));
    image.set_hexpand(true);
    row3.append(&image);
    let command = Entry::new();
    command.set_placeholder_text(Some("команда (аргументы через пробел)"));
    command.set_hexpand(true);
    row3.append(&command);
    let env_file = Entry::new();
    env_file.set_placeholder_text(Some("env-file"));
    env_file.set_width_chars(10);
    row3.append(&env_file);
    let secrets_file = Entry::new();
    secrets_file.set_placeholder_text(Some("secrets-file"));
    secrets_file.set_width_chars(10);
    row3.append(&secrets_file);
    let flavor = Entry::new();
    flavor.set_placeholder_text(Some("flavor"));
    flavor.set_width_chars(10);
    row3.append(&flavor);
    let timeout = Entry::new();
    timeout.set_placeholder_text(Some("timeout"));
    timeout.set_width_chars(8);
    row3.append(&timeout);
    let run_btn = Button::new();
    run_btn.set_label("Запустить");
    run_btn.add_css_class("suggested-action");
    row3.append(&run_btn);
    root.append(&row3);

    let row4 = Box::new(Orientation::Horizontal, 8);
    let schedule = Entry::new();
    schedule.set_placeholder_text(Some("расписание: hourly/daily/weekly/..."));
    schedule.set_hexpand(true);
    row4.append(&schedule);
    let sched_run_btn = Button::new();
    sched_run_btn.set_label("Создать scheduled");
    row4.append(&sched_run_btn);
    let sched_ps_btn = Button::new();
    sched_ps_btn.set_label("scheduled ps");
    row4.append(&sched_ps_btn);
    let sched_inspect_btn = Button::new();
    sched_inspect_btn.set_label("scheduled inspect");
    row4.append(&sched_inspect_btn);
    let sched_suspend_btn = Button::new();
    sched_suspend_btn.set_label("suspend");
    row4.append(&sched_suspend_btn);
    let sched_resume_btn = Button::new();
    sched_resume_btn.set_label("resume");
    row4.append(&sched_resume_btn);
    let sched_delete_btn = Button::new();
    sched_delete_btn.set_label("delete");
    sched_delete_btn.add_css_class("destructive-action");
    row4.append(&sched_delete_btn);
    root.append(&row4);

    let row5 = Box::new(Orientation::Horizontal, 8);
    let uv_script = Entry::new();
    uv_script.set_placeholder_text(Some("UV script (локальный файл или URL)"));
    uv_script.set_hexpand(true);
    row5.append(&uv_script);
    let uv_with = Entry::new();
    uv_with.set_placeholder_text(Some("--with packages"));
    row5.append(&uv_with);
    let uv_python = Entry::new();
    uv_python.set_placeholder_text(Some("python"));
    uv_python.set_width_chars(8);
    row5.append(&uv_python);
    let uv_detach = CheckButton::with_label("detach");
    row5.append(&uv_detach);
    let uv_run_btn = Button::new();
    uv_run_btn.set_label("uv run");
    uv_run_btn.add_css_class("suggested-action");
    row5.append(&uv_run_btn);
    root.append(&row5);

    let status = Label::new(Some(""));
    status.set_halign(gtk4::Align::Start);
    status.add_css_class("hf-gui-row-meta");
    status.set_wrap(true);
    root.append(&status);

    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    let result = Label::new(Some(""));
    result.set_halign(gtk4::Align::Start);
    result.set_valign(gtk4::Align::Start);
    result.set_wrap(true);
    result.set_selectable(true);
    result.add_css_class("hf-gui-row-meta");
    scrolled.set_child(Some(&result));
    root.append(&scrolled);

    (
        root,
        JobsWidgets {
            namespace,
            job_id,
            image,
            command,
            env_file,
            secrets_file,
            flavor,
            timeout,
            schedule,
            tail,
            ps_btn,
            run_btn,
            inspect_btn,
            logs_btn,
            cancel_btn,
            stats_btn,
            hardware_btn,
            sched_run_btn,
            sched_ps_btn,
            sched_inspect_btn,
            sched_delete_btn,
            sched_suspend_btn,
            sched_resume_btn,
            uv_script,
            uv_with,
            uv_python,
            uv_detach,
            uv_run_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &JobsWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}
