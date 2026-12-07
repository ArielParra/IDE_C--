use gtk::prelude::*;
use gtk::{Label, Notebook, ScrolledWindow, TextView};
use std::cell::RefCell;
use std::rc::Rc;
use crate::ui::panels::AstView;
use crate::ui::panels::TmPanel;

pub struct PanelNotebooks {
    pub debug: Notebook,
    pub errors: Notebook,
    pub lexic_view: Rc<RefCell<TextView>>,
    pub errors_view: Rc<RefCell<TextView>>,
    pub syntax_errors_view: Rc<RefCell<TextView>>,
    pub semantic_errors_view: Rc<RefCell<TextView>>,
    pub semantic_view: Rc<RefCell<TextView>>,
    pub semantic_ast_view: Rc<RefCell<AstView>>,
    pub ast_view: Rc<RefCell<AstView>>,
    pub tm_panel: Rc<TmPanel>,
}

pub fn create_panels() -> PanelNotebooks {
    let lexic_view = Rc::new(RefCell::new(TextView::new()));
    let errors_view = Rc::new(RefCell::new(TextView::new()));
    let syntax_errors_view = Rc::new(RefCell::new(TextView::new()));
    let semantic_errors_view = Rc::new(RefCell::new(TextView::new()));
    let semantic_view = Rc::new(RefCell::new(TextView::new()));
    let semantic_ast_view = Rc::new(RefCell::new(AstView::new()));
    let ast_view = Rc::new(RefCell::new(AstView::new()));
    let tm_panel = TmPanel::new();

    let debug_notebook = create_debug_notebook(&lexic_view, &semantic_ast_view, &ast_view, &tm_panel);
    let errors_notebook = create_errors_notebook(&errors_view, &syntax_errors_view, &semantic_errors_view, &tm_panel);

    PanelNotebooks {
        debug: debug_notebook,
        errors: errors_notebook,
        lexic_view,
        errors_view,
        syntax_errors_view,
        semantic_errors_view,
        semantic_view,
        semantic_ast_view,
        ast_view,
        tm_panel,
    }
}

fn create_debug_notebook(
    lexic_view: &Rc<RefCell<TextView>>,
    semantic_ast_view: &Rc<RefCell<AstView>>,
    ast_view: &Rc<RefCell<AstView>>,
    tm_panel: &Rc<TmPanel>,
) -> Notebook {
    let notebook = Notebook::new();
    let labels = [
        "Lexic",
        "Syntax",
        "Semantic",
        "Hash Table",
        "Generación TM",
        "Código Intermedio",
        "Código 3 Direcciones",
    ];

    for (i, name) in labels.iter().enumerate() {
        let widget: gtk::Widget = if i == 0 {
            let tv = lexic_view.borrow().clone();
            tv.set_editable(false);
            with_copy_button(&tv)
        } else if i == 1 {
            let scrolled = ast_view.borrow().widget();
            scrolled.upcast()
        } else if i == 2 {
            semantic_ast_view.borrow().widget_with_attributes()
        } else if i == 3 {
            semantic_ast_view.borrow().widget_hash_table()
        } else if i == 4 {
            tm_panel.gen_widget()
        } else if i == 5 {
            tm_panel.tm_widget()
        } else {
            tm_panel.ci_widget()
        };

        let label = Label::new(Some(name));
        notebook.append_page(&widget, Some(&label));
    }

    notebook
}

fn create_errors_notebook(
    errors_view: &Rc<RefCell<TextView>>, 
    syntax_errors_view: &Rc<RefCell<TextView>>,
    semantic_errors_view: &Rc<RefCell<TextView>>,
    tm_panel: &Rc<TmPanel>,
) -> Notebook {
    let notebook = Notebook::new();
    let labels = [
        "Lexic Errors",
        "Syntax Errors",
        "Semantic Errors",
        "Ejecución TM",
        "Memoria TM",
        "Traza TM",
    ];

    for (i, name) in labels.iter().enumerate() {
        let widget: gtk::Widget = if i == 0 {
            let tv = errors_view.borrow().clone();
            tv.set_editable(false);
            with_copy_button(&tv)
        } else if i == 1 {
            let tv = syntax_errors_view.borrow().clone();
            tv.set_editable(false);
            with_copy_button(&tv)
        } else if i == 2 {
            let tv = semantic_errors_view.borrow().clone();
            tv.set_editable(false);
            with_copy_button(&tv)
        } else if i == 3 {
            tm_panel.execution_widget()
        } else if i == 4 {
            tm_panel.memory_widget()
        } else {
            tm_panel.trace_widget()
        };

        let label = Label::new(Some(name));
        notebook.append_page(&widget, Some(&label));
    }

    notebook
}

pub(crate) fn with_copy_button(tv: &TextView) -> gtk::Widget {
    let overlay = gtk::Overlay::new();
    
    let scrolled = ScrolledWindow::builder()
        .child(tv)
        .vexpand(true)
        .hexpand(true)
        .build();
        
    overlay.set_child(Some(&scrolled));
    
    let copy_btn = gtk::Button::builder()
        .tooltip_text("Copy Output")
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(8)
        .margin_end(24)
        .build();
        
    let icon = gtk::Image::from_icon_name("edit-copy-symbolic");
    copy_btn.set_child(Some(&icon));
    copy_btn.add_css_class("flat");
    
    let tv_clone = tv.clone();
    copy_btn.connect_clicked(move |_| {
        let buffer = tv_clone.buffer();
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).to_string();
        tv_clone.clipboard().set_text(&text);
    });
    
    overlay.add_overlay(&copy_btn);
    
    overlay.upcast()
}
