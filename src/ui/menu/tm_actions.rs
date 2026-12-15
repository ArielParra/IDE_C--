use gtk::prelude::*;
use gtk::{gio, Application, ApplicationWindow, Notebook};
use std::path::PathBuf;
use std::rc::Rc;

use crate::compiler::codegen;
use crate::file_manager;
use crate::models::FileState;
use crate::ui::panels::TmPanel;

/// Página del árbol de generación en el panel de depuración.
const GEN_TREE_PAGE: u32 = 4;
/// Página del área "Código Intermedio" (.tm) en el panel de depuración.
const TM_CODE_PAGE: u32 = 5;
/// Página de la consola "Ejecución TM" en el panel inferior.
const TM_CONSOLE_PAGE: u32 = 3;
/// Página "Memoria y Traza TM" en el panel inferior.
const TM_MEMORY_PAGE: u32 = 4;

/// Registra la generación de código (`codegen`, `intermedio`) y la ejecución
/// en la máquina TM (`ejecutar`, `run`).
pub fn register_tm_actions(
    app: &Application,
    window: &ApplicationWindow,
    buffer: &impl IsA<gtk::TextBuffer>,
    file_state: FileState,
    tm_panel: Rc<TmPanel>,
    debug_notebook: Notebook,
    errors_notebook: Notebook,
) {
    let buffer: gtk::TextBuffer = buffer.as_ref().clone();

    // Marca como desactualizado el código mostrado cuando cambia el fuente.
    let panel = tm_panel.clone();
    buffer.connect_changed(move |_| panel.mark_stale());

    // codegen: genera .tm y .ci a partir del fuente actual (sin repetir las vistas de fases).
    let codegen_action = gio::SimpleAction::new("codegen", None);
    {
        let buffer = buffer.clone();
        let file_state = file_state.clone();
        let panel = tm_panel.clone();
        let debug_notebook = debug_notebook.clone();
        let errors_notebook = errors_notebook.clone();
        codegen_action.connect_activate(move |_, _| {
            generate(&buffer, &file_state, &panel, &debug_notebook, &errors_notebook);
        });
    }
    app.add_action(&codegen_action);

    // compile-phases: las tres fases en sus pestañas (acción "semantic") y luego la generación.
    let compile_action = gio::SimpleAction::new("compile-phases", None);
    {
        let app_clone = app.clone();
        let window = window.clone();
        compile_action.connect_activate(move |_, _| {
            file_manager::file_ops::flash_action_button(&window, "app.compile-phases");
            app_clone.activate_action("semantic", None);
            app_clone.activate_action("codegen", None);
        });
    }
    app.add_action(&compile_action);

    // intermedio: todas las fases + generación (menú Compiler > Intermediate Code).
    let intermedio_action = gio::SimpleAction::new("intermedio", None);
    {
        let app_clone = app.clone();
        intermedio_action.connect_activate(move |_, _| {
            app_clone.activate_action("compile-phases", None);
        });
    }
    app.add_action(&intermedio_action);

    // Entradas del menú Compiler que reutilizan las fases existentes.
    for (alias, target) in [("lexico", "lexical"), ("sintactico", "syntax"), ("semantico", "semantic")] {
        let action = gio::SimpleAction::new(alias, None);
        let app_clone = app.clone();
        action.connect_activate(move |_, _| app_clone.activate_action(target, None));
        app.add_action(&action);
    }

    // tm-paso: ejecuta una instrucción TM (compila antes si el fuente cambió).
    let step_action = gio::SimpleAction::new("tm-paso", None);
    {
        let app_clone = app.clone();
        let buffer = buffer.clone();
        let panel = tm_panel.clone();
        let debug_notebook = debug_notebook.clone();
        let errors_notebook = errors_notebook.clone();
        step_action.connect_activate(move |_, _| {
            let source = buffer_text(&buffer);
            let up_to_date = panel
                .compiled
                .borrow()
                .as_ref()
                .is_some_and(|program| program.source == source);
            if !up_to_date {
                app_clone.activate_action("compile-phases", None);
            }
            if panel.compiled.borrow().is_some() {
                debug_notebook.set_current_page(Some(TM_CODE_PAGE));
                show_tm_page(&errors_notebook);
                panel.step_once();
            }
        });
    }
    app.add_action(&step_action);

    // ejecutar / run: compila si el .tm no corresponde al fuente actual y ejecuta en la TM.
    for name in ["ejecutar", "run"] {
        let action = gio::SimpleAction::new(name, None);
        let app_clone = app.clone();
        let window = window.clone();
        let buffer = buffer.clone();
        let panel = tm_panel.clone();
        let errors_notebook = errors_notebook.clone();
        action.connect_activate(move |_, _| {
            file_manager::file_ops::flash_action_button(&window, "app.ejecutar");
            let source = buffer_text(&buffer);
            let up_to_date = panel
                .compiled
                .borrow()
                .as_ref()
                .is_some_and(|program| program.source == source);
            if !up_to_date {
                app_clone.activate_action("compile-phases", None);
            }
            if panel.compiled.borrow().is_some() {
                show_tm_page(&errors_notebook);
                panel.start_run();
            }
        });
        app.add_action(&action);
    }
}

fn generate(
    buffer: &gtk::TextBuffer,
    file_state: &FileState,
    panel: &TmPanel,
    debug_notebook: &Notebook,
    errors_notebook: &Notebook,
) {
    let source = buffer_text(buffer);
    let (tm_path, ci_path) = output_paths(file_state);
    let tm_name = tm_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    match codegen::compile(&source, &tm_name) {
        Ok(output) => {
            let write_error = std::fs::write(&tm_path, &output.tm_code)
                .and_then(|_| std::fs::write(&ci_path, &output.ci_code))
                .err()
                .map(|e| e.to_string());
            panel.show_compiled(&output, source, tm_path, ci_path, write_error);
            // Si se estaba viendo el árbol de generación se conserva; si no, se muestra el .tm.
            if debug_notebook.current_page() != Some(GEN_TREE_PAGE) {
                debug_notebook.set_current_page(Some(TM_CODE_PAGE));
            }
            show_tm_page(&errors_notebook);
        }
        Err(failure) => {
            panel.show_failure(&failure);
            debug_notebook.set_current_page(Some(TM_CODE_PAGE));
            let page = match failure.phase {
                "léxico" => 0,
                "sintáctico" => 1,
                _ => 2,
            };
            errors_notebook.set_current_page(Some(page));
        }
    }
}

/// foo.c-- -> (foo.tm, foo.ci) junto al fuente; sin archivo, en el directorio actual.
fn output_paths(file_state: &FileState) -> (PathBuf, PathBuf) {
    let base = file_state
        .borrow()
        .clone()
        .unwrap_or_else(|| PathBuf::from("untitled.c--"));
    (base.with_extension("tm"), base.with_extension("ci"))
}

fn buffer_text(buffer: &gtk::TextBuffer) -> String {
    buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .to_string()
}

/// Muestra la consola TM, salvo que ya se esté viendo Memoria y Traza TM.
fn show_tm_page(errors_notebook: &Notebook) {
    if errors_notebook.current_page() != Some(TM_MEMORY_PAGE) {
        errors_notebook.set_current_page(Some(TM_CONSOLE_PAGE));
    }
}
