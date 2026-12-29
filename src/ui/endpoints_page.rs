//! Inference Endpoints page.

use gtk4::prelude::*;
use crate::ui::select::Select;
use gtk4::{Box, Button, Entry, Label, Orientation};

pub struct EndpointsWidgets {
    pub namespace: Entry,
    pub name: Entry,
    pub repo: Entry,
    pub framework: Entry,
    pub accelerator: Entry,
    pub instance_size: Entry,
    pub instance_type: Entry,
    pub region: Entry,
    pub vendor: Entry,
    pub task: Entry,
    pub min_replica: Entry,
    pub max_replica: Entry,
    pub scale_timeout: Entry,
    pub scaling_metric: Select,
    pub threshold: Entry,
    pub list_btn: Button,
    pub describe_btn: Button,
    pub catalog_btn: Button,
    pub deploy_btn: Button,
    pub catalog_deploy_btn: Button,
    pub update_btn: Button,
    pub pause_btn: Button,
    pub resume_btn: Button,
    pub scale_zero_btn: Button,
    pub delete_btn: Button,
    pub status: Label,
    pub result: Label,
}

pub fn build() -> (Box, EndpointsWidgets) {
    let root = Box::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let heading = Label::new(Some("Inference Endpoints"));
    heading.set_halign(gtk4::Align::Start);
    heading.add_css_class("title-3");
    root.append(&heading);

    let row1 = Box::new(Orientation::Horizontal, 8);
    let namespace = Entry::new();
    namespace.set_placeholder_text(Some("namespace"));
    row1.append(&namespace);
    let name = Entry::new();
    name.set_placeholder_text(Some("endpoint name"));
    name.set_hexpand(true);
    row1.append(&name);
    let list_btn = Button::new();
    list_btn.set_label("list");
    row1.append(&list_btn);
    let describe_btn = Button::new();
    describe_btn.set_label("describe");
    row1.append(&describe_btn);
    let catalog_btn = Button::new();
    catalog_btn.set_label("catalog list");
    row1.append(&catalog_btn);
    root.append(&row1);

    let row2 = Box::new(Orientation::Horizontal, 8);
    let repo = Entry::new();
    repo.set_placeholder_text(Some("repo: user/model"));
    repo.set_hexpand(true);
    row2.append(&repo);
    let framework = Entry::new();
    framework.set_placeholder_text(Some("framework"));
    framework.set_width_chars(10);
    row2.append(&framework);
    let accelerator = Entry::new();
    accelerator.set_placeholder_text(Some("accelerator"));
    accelerator.set_width_chars(10);
    row2.append(&accelerator);
    let instance_size = Entry::new();
    instance_size.set_placeholder_text(Some("instance-size"));
    instance_size.set_width_chars(10);
    row2.append(&instance_size);
    let instance_type = Entry::new();
    instance_type.set_placeholder_text(Some("instance-type"));
    instance_type.set_width_chars(10);
    row2.append(&instance_type);
    let region = Entry::new();
    region.set_placeholder_text(Some("region"));
    region.set_width_chars(8);
    row2.append(&region);
    let vendor = Entry::new();
    vendor.set_placeholder_text(Some("vendor"));
    vendor.set_width_chars(8);
    row2.append(&vendor);
    let task = Entry::new();
    task.set_placeholder_text(Some("task"));
    task.set_width_chars(10);
    row2.append(&task);
    root.append(&row2);

    let row3 = Box::new(Orientation::Horizontal, 8);
    let min_replica = Entry::new();
    min_replica.set_placeholder_text(Some("min-replica"));
    min_replica.set_width_chars(8);
    row3.append(&min_replica);
    let max_replica = Entry::new();
    max_replica.set_placeholder_text(Some("max-replica"));
    max_replica.set_width_chars(8);
    row3.append(&max_replica);
    let scale_timeout = Entry::new();
    scale_timeout.set_placeholder_text(Some("scale-to-zero-timeout"));
    scale_timeout.set_width_chars(14);
    row3.append(&scale_timeout);
    let scaling_metric = Select::new();
    scaling_metric.append(Some(""), "metric");
    scaling_metric.append(Some("pendingRequests"), "pendingRequests");
    scaling_metric.append(Some("hardwareUsage"), "hardwareUsage");
    scaling_metric.set_active_id(Some(""));
    row3.append(scaling_metric.widget());
    let threshold = Entry::new();
    threshold.set_placeholder_text(Some("threshold"));
    threshold.set_width_chars(8);
    row3.append(&threshold);
    let deploy_btn = Button::new();
    deploy_btn.set_label("deploy");
    deploy_btn.add_css_class("suggested-action");
    row3.append(&deploy_btn);
    let catalog_deploy_btn = Button::new();
    catalog_deploy_btn.set_label("catalog deploy");
    row3.append(&catalog_deploy_btn);
    root.append(&row3);

    let row4 = Box::new(Orientation::Horizontal, 8);
    let update_btn = Button::new();
    update_btn.set_label("update");
    row4.append(&update_btn);
    let pause_btn = Button::new();
    pause_btn.set_label("pause");
    row4.append(&pause_btn);
    let resume_btn = Button::new();
    resume_btn.set_label("resume");
    row4.append(&resume_btn);
    let scale_zero_btn = Button::new();
    scale_zero_btn.set_label("scale-to-zero");
    row4.append(&scale_zero_btn);
    let delete_btn = Button::new();
    delete_btn.set_label("delete");
    delete_btn.add_css_class("destructive-action");
    row4.append(&delete_btn);
    root.append(&row4);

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
        EndpointsWidgets {
            namespace,
            name,
            repo,
            framework,
            accelerator,
            instance_size,
            instance_type,
            region,
            vendor,
            task,
            min_replica,
            max_replica,
            scale_timeout,
            scaling_metric,
            threshold,
            list_btn,
            describe_btn,
            catalog_btn,
            deploy_btn,
            catalog_deploy_btn,
            update_btn,
            pause_btn,
            resume_btn,
            scale_zero_btn,
            delete_btn,
            status,
            result,
        },
    )
}

pub fn set_result(widgets: &EndpointsWidgets, status: &str, text: &str) {
    widgets.status.set_text(status);
    widgets.result.set_text(text);
}
