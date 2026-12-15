use gtk::prelude::*;
use gtk::{Box as GtkBox, Button, Entry, Label, Orientation, TextBuffer, TextView};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

use crate::compiler::codegen::tm::{format_value, StepResult, TmMachine, DADDR_SIZE, NO_REGS};
use crate::compiler::codegen::{tm_address, CompileFailure, CompileOutput};
use crate::compiler::semantic::Symbol;
use crate::ui::panels::notebook::with_copy_button;
use crate::ui::panels::AstView;

/// Pasos máximos por tramo de ejecución antes de considerar un ciclo infinito.
const MAX_STEPS: u64 = 5_000_000;
/// Líneas máximas de la traza (los programas con ciclos largos la truncan).
const TRACE_LIMIT: usize = 20_000;

/// Programa compilado cuyo .tm está mostrado en el área "Código Intermedio".
pub struct CompiledProgram {
    pub source: String,
    pub tm_path: PathBuf,
    pub symbols: Vec<Symbol>,
}

/// Áreas de generación y ejecución: código TM (.tm), código de tres
/// direcciones (.ci), consola de la máquina TM y estado de su memoria.
pub struct TmPanel {
    pub gen_view: Rc<RefCell<AstView>>,
    pub gen_header: Label,
    pub tm_view: TextView,
    pub tm_header: Label,
    pub ci_view: TextView,
    pub ci_header: Label,
    pub console: TextView,
    pub status: Label,
    pub input_entry: Entry,
    pub send_button: Button,
    pub run_button: Button,
    pub stop_button: Button,
    pub step_button: Button,
    pub continue_button: Button,
    pub back_button: Button,
    pub memory_view: TextView,
    pub trace_view: TextView,
    pub compiled: RefCell<Option<CompiledProgram>>,
    pub stale: Cell<bool>,
    machine: RefCell<Option<TmMachine>>,
    /// Línea del listado .tm donde está cada dirección de instrucción.
    tm_lines: RefCell<std::collections::HashMap<usize, i32>>,
    /// true si se ejecuta instrucción por instrucción (botón Paso).
    stepping: Cell<bool>,
    trace_lines: Cell<usize>,
    /// Datos escritos para IN en la ejecución actual (para poder retroceder).
    inputs_log: RefCell<Vec<f64>>,
    /// Entradas que se vuelven a dar automáticamente al re-ejecutar (paso atrás).
    replay_inputs: RefCell<VecDeque<f64>>,
    /// Instrucciones ejecutadas en la última ejecución (aunque ya terminó).
    last_steps: Cell<u64>,
}

impl TmPanel {
    pub fn new() -> Rc<Self> {
        let monospace_view = || {
            let tv = TextView::new();
            tv.set_editable(false);
            tv.set_monospace(true);
            tv.set_left_margin(8);
            tv.set_top_margin(6);
            tv
        };
        let header = |text: &str| {
            let label = Label::new(None);
            label.set_markup(text);
            label.set_xalign(0.0);
            label.set_wrap(true);
            label.set_margin_start(8);
            label.set_margin_top(4);
            label.set_margin_bottom(4);
            label
        };

        let panel = Rc::new(Self {
            gen_view: Rc::new(RefCell::new(AstView::new())),
            gen_header: header("<b>Generación de código</b> — recorrido del árbol validado: regla aplicada en cada nodo e instrucciones TM que produce."),
            tm_view: monospace_view(),
            tm_header: header("<b>Código Intermedio</b> — instrucciones TM (.tm). Compile el programa para generarlo."),
            ci_view: monospace_view(),
            ci_header: header("<b>Código intermedio de tres direcciones</b> (.ci) — salida didáctica, no se ejecuta en la TM."),
            console: monospace_view(),
            status: header("<b>Máquina TM</b> — sin programa cargado."),
            input_entry: Entry::builder()
                .placeholder_text("Dato para IN")
                .width_chars(10)
                .sensitive(false)
                .build(),
            send_button: Button::builder().label("Enviar").sensitive(false).build(),
            run_button: Button::builder()
                .label("▶ Ejecutar")
                .action_name("app.ejecutar")
                .tooltip_text("Compila si es necesario y ejecuta el .tm en la máquina TM (Ctrl+R)")
                .build(),
            stop_button: Button::builder().label("■ Detener").sensitive(false).build(),
            step_button: Button::builder()
                .label("⏭ Paso")
                .action_name("app.tm-paso")
                .tooltip_text("Ejecuta una sola instrucción TM y la resalta en Código Intermedio")
                .build(),
            continue_button: Button::builder()
                .label("⏩ Continuar")
                .sensitive(false)
                .tooltip_text("Continúa la ejecución hasta el siguiente IN o HALT")
                .build(),
            back_button: Button::builder()
                .label("⏮ Atrás")
                .tooltip_text("Regresa una instrucción: vuelve a ejecutar el programa hasta el paso anterior")
                .build(),
            memory_view: monospace_view(),
            trace_view: monospace_view(),
            compiled: RefCell::new(None),
            stale: Cell::new(false),
            machine: RefCell::new(None),
            tm_lines: RefCell::new(std::collections::HashMap::new()),
            stepping: Cell::new(false),
            trace_lines: Cell::new(0),
            inputs_log: RefCell::new(Vec::new()),
            replay_inputs: RefCell::new(VecDeque::new()),
            last_steps: Cell::new(0),
        });
        panel.create_tags();

        let p = panel.clone();
        panel.input_entry.connect_activate(move |_| p.submit_input());
        let p = panel.clone();
        panel.send_button.connect_clicked(move |_| p.submit_input());
        let p = panel.clone();
        panel.stop_button.connect_clicked(move |_| p.stop("Ejecución detenida por el usuario."));
        let p = panel.clone();
        panel.continue_button.connect_clicked(move |_| p.continue_execution());
        let p = panel.clone();
        panel.back_button.connect_clicked(move |_| p.step_back());
        panel
    }

    fn create_tags(&self) {
        let tm = self.tm_view.buffer();
        tm.create_tag(Some("addr"), &[("foreground", &"#d19a66"), ("weight", &700i32)]);
        tm.create_tag(Some("opcode"), &[("foreground", &"#3b8eea"), ("weight", &700i32)]);
        tm.create_tag(Some("operands"), &[("foreground", &"#2aa876")]);
        tm.create_tag(Some("comment"), &[("foreground", &"#8a8a8a"), ("style", &gtk::pango::Style::Italic)]);
        tm.create_tag(Some("error"), &[("foreground", &"#f44747"), ("weight", &700i32)]);
        tm.create_tag(Some("current"), &[("paragraph-background", &"rgba(244,163,0,0.35)")]);

        let ci = self.ci_view.buffer();
        ci.create_tag(Some("comment"), &[("foreground", &"#8a8a8a"), ("style", &gtk::pango::Style::Italic)]);
        ci.create_tag(Some("label"), &[("foreground", &"#d19a66"), ("weight", &700i32)]);
        ci.create_tag(Some("jump"), &[("foreground", &"#3b8eea"), ("weight", &700i32)]);

        let console = self.console.buffer();
        console.create_tag(Some("system"), &[("foreground", &"#8a8a8a"), ("style", &gtk::pango::Style::Italic)]);
        console.create_tag(Some("prompt"), &[("foreground", &"#3b8eea"), ("weight", &700i32)]);
        console.create_tag(Some("error"), &[("foreground", &"#f44747"), ("weight", &700i32)]);
        console.create_tag(Some("ok"), &[("foreground", &"#2aa876"), ("weight", &700i32)]);

        let trace = self.trace_view.buffer();
        trace.create_tag(Some("header"), &[("weight", &700i32)]);
        trace.create_tag(Some("jump"), &[("foreground", &"#3b8eea")]);
        trace.create_tag(Some("system"), &[("foreground", &"#8a8a8a"), ("style", &gtk::pango::Style::Italic)]);
    }

    // ------------------------------------------------------------------ widgets

    pub fn tm_widget(&self) -> gtk::Widget {
        let container = GtkBox::new(Orientation::Vertical, 0);
        container.append(&self.tm_header);
        let legend = Label::new(None);
        legend.set_markup(
            "<small><span foreground=\"#d19a66\"><b>dirección:</b></span>  \
             <span foreground=\"#3b8eea\"><b>OPCODE</b></span>  \
             <span foreground=\"#2aa876\">r,s,t | r,d(s)</span>  \
             <span foreground=\"#8a8a8a\"><i>comentario</i></span></small>",
        );
        legend.set_xalign(0.0);
        legend.set_margin_start(8);
        legend.set_margin_bottom(4);
        container.append(&legend);
        container.append(&with_copy_button(&self.tm_view));
        container.upcast()
    }

    pub fn gen_widget(&self) -> gtk::Widget {
        let container = GtkBox::new(Orientation::Vertical, 0);
        container.append(&self.gen_header);
        let legend = Label::new(None);
        legend.set_markup(
            "<small>Cada nodo del árbol indica la regla de traducción (como cgen.c).              <b>TM</b> = instrucción emitida · <b>↳</b> = reserva/relleno de saltos (emitSkip, emitBackup, emitRestore).              Doble clic en un nodo para ir a su línea en el fuente.</small>",
        );
        legend.set_xalign(0.0);
        legend.set_wrap(true);
        legend.set_margin_start(8);
        legend.set_margin_bottom(4);
        container.append(&legend);
        container.append(&self.gen_view.borrow().widget());
        container.upcast()
    }

    pub fn ci_widget(&self) -> gtk::Widget {
        let container = GtkBox::new(Orientation::Vertical, 0);
        container.append(&self.ci_header);
        container.append(&with_copy_button(&self.ci_view));
        container.upcast()
    }

    /// Barra de la máquina TM: estado, entrada para IN y controles de ejecución.
    /// Va encima de las pestañas inferiores para usarla desde cualquiera de ellas.
    pub fn controls_widget(&self) -> gtk::Widget {
        let container = GtkBox::new(Orientation::Vertical, 0);
        container.append(&self.status);

        let controls = GtkBox::new(Orientation::Horizontal, 6);
        controls.set_margin_start(8);
        controls.set_margin_end(8);
        controls.set_margin_bottom(4);
        controls.append(&Label::new(Some("IN:")));
        controls.append(&self.input_entry);
        controls.append(&self.send_button);
        controls.append(&self.run_button);
        controls.append(&self.back_button);
        controls.append(&self.step_button);
        controls.append(&self.continue_button);
        controls.append(&self.stop_button);
        self.send_button.add_css_class("suggested-action");
        self.stop_button.add_css_class("destructive-action");
        container.append(&controls);
        container.upcast()
    }

    pub fn execution_widget(&self) -> gtk::Widget {
        with_copy_button(&self.console)
    }

    /// Memoria TM y Traza TM lado a lado en la misma pestaña.
    pub fn memory_trace_widget(&self) -> gtk::Widget {
        let titled = |title: &str, view: &TextView| {
            let column = GtkBox::new(Orientation::Vertical, 0);
            let label = Label::new(None);
            label.set_markup(title);
            label.set_xalign(0.0);
            label.set_margin_start(8);
            label.set_margin_top(4);
            label.set_margin_bottom(2);
            column.append(&label);
            column.append(&with_copy_button(view));
            column
        };
        let paned = gtk::Paned::new(Orientation::Horizontal);
        paned.set_start_child(Some(&titled("<b>Memoria TM</b>", &self.memory_view)));
        paned.set_end_child(Some(&titled("<b>Traza TM</b>", &self.trace_view)));
        paned.set_resize_start_child(true);
        paned.set_resize_end_child(true);
        paned.set_shrink_start_child(false);
        paned.set_shrink_end_child(false);
        // Mitad y mitad al mostrarse por primera vez.
        paned.connect_map(|paned| {
            let width = paned.width();
            if width > 0 && paned.position() == 0 {
                paned.set_position(width / 2);
            }
        });
        paned.set_position(420);
        paned.upcast()
    }

    // ------------------------------------------------------------ compilación

    pub fn show_compiled(
        &self,
        output: &CompileOutput,
        source: String,
        tm_path: PathBuf,
        ci_path: PathBuf,
        write_error: Option<String>,
    ) {
        self.stop_silently();
        self.reset_history();
        self.gen_view.borrow().populate(&output.gen_tree);
        self.trace_view.buffer().set_text("");
        self.fill_tm_view(&output.tm_code);
        self.fill_ci_view(&output.ci_code);
        let count = output
            .tm_code
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('*'))
            .count();
        let tm_name = file_name(&tm_path);
        self.tm_header.set_markup(&format!(
            "<b>Código Intermedio</b> — instrucciones TM del archivo <tt>{}</tt> ({} instrucciones)",
            glib::markup_escape_text(&tm_name),
            count
        ));
        self.ci_header.set_markup(&format!(
            "<b>Código intermedio de tres direcciones</b> — archivo <tt>{}</tt> (salida didáctica, no se ejecuta en la TM)",
            glib::markup_escape_text(&file_name(&ci_path))
        ));

        let console = self.console.buffer();
        console.set_text("");
        if let Some(error) = write_error {
            append(&console, &format!("No se pudo escribir el archivo de salida: {}\n", error), Some("error"));
            *self.compiled.borrow_mut() = None;
            return;
        }
        append(
            &console,
            &format!("Compilación correcta: se generó {} con {} instrucciones TM.\n", tm_name, count),
            Some("ok"),
        );
        append(&console, "Presione \"▶ Ejecutar\" (Ctrl+R) para cargarlo en el simulador.\n", Some("system"));
        self.status.set_markup(&format!(
            "<b>Máquina TM</b> — listo para ejecutar <tt>{}</tt>",
            glib::markup_escape_text(&tm_name)
        ));
        self.fill_memory_view(None, &output.symbols);
        *self.compiled.borrow_mut() = Some(CompiledProgram {
            source,
            tm_path,
            symbols: output.symbols.clone(),
        });
        self.stale.set(false);
    }

    pub fn show_failure(&self, failure: &CompileFailure) {
        self.stop_silently();
        self.reset_history();
        *self.compiled.borrow_mut() = None;
        self.stale.set(false);
        let tm = self.tm_view.buffer();
        tm.set_text("");
        append(
            &tm,
            &format!(
                "No se generó código: el análisis {} encontró {} error(es).\n\n",
                failure.phase,
                failure.messages.len()
            ),
            Some("error"),
        );
        for message in &failure.messages {
            append(&tm, &format!("  • {}\n", message), None);
        }
        self.ci_view.buffer().set_text("");
        self.gen_view.borrow().clear();
        self.trace_view.buffer().set_text("");
        self.tm_header.set_markup("<b>Código Intermedio</b> — <span foreground=\"#f44747\">sin código: corrija los errores y vuelva a compilar</span>");
        let console = self.console.buffer();
        console.set_text("");
        append(
            &console,
            &format!("No se puede ejecutar: la compilación falló en el análisis {}.\n", failure.phase),
            Some("error"),
        );
        self.status.set_markup("<b>Máquina TM</b> — sin programa cargado.");
        self.memory_view.buffer().set_text("");
    }

    pub fn mark_stale(&self) {
        if self.compiled.borrow().is_some() && !self.stale.get() {
            self.stale.set(true);
            self.tm_header.set_markup(
                "<b>Código Intermedio</b> — <span foreground=\"#f4a300\">⚠ el fuente cambió; este código ya no corresponde al programa actual. Vuelva a compilar.</span>",
            );
        }
    }

    fn fill_tm_view(&self, text: &str) {
        let buffer = self.tm_view.buffer();
        buffer.set_text("");
        let mut tm_lines = self.tm_lines.borrow_mut();
        tm_lines.clear();
        for (index, line) in text.lines().enumerate() {
            if let Some(Ok(addr)) = line.split_once(':').map(|(a, _)| a.trim().parse::<usize>()) {
                tm_lines.insert(addr, index as i32);
            }
            let trimmed = line.trim_start();
            if trimmed.is_empty() {
                append(&buffer, "\n", None);
                continue;
            }
            if trimmed.starts_with('*') {
                append(&buffer, &format!("{}\n", line), Some("comment"));
                continue;
            }
            // "  5:     ST  0,0(6) \tcomentario"
            let (addr, rest) = line.split_once(':').unwrap_or(("", line));
            let (code, comment) = rest.split_once('\t').unwrap_or((rest, ""));
            let code_trim = code.trim_start();
            let pad = &code[..code.len() - code_trim.len()];
            let (opcode, operands) = code_trim.split_once(char::is_whitespace).unwrap_or((code_trim, ""));
            append(&buffer, &format!("{}:", addr), Some("addr"));
            append(&buffer, pad, None);
            append(&buffer, opcode, Some("opcode"));
            append(&buffer, &format!(" {}", operands), Some("operands"));
            if !comment.is_empty() {
                append(&buffer, &format!("\t{}", comment), Some("comment"));
            }
            append(&buffer, "\n", None);
        }
    }

    fn fill_ci_view(&self, text: &str) {
        let buffer = self.ci_view.buffer();
        buffer.set_text("");
        for line in text.lines() {
            let tag = if line.starts_with('#') {
                Some("comment")
            } else if line.starts_with("label ") {
                Some("label")
            } else if line.starts_with("goto ") || line.starts_with("if_") {
                Some("jump")
            } else {
                None
            };
            append(&buffer, &format!("{}\n", line), tag);
        }
    }

    fn fill_memory_view(&self, machine: Option<&TmMachine>, symbols: &[Symbol]) {
        let mut text = String::from("REGISTROS\n");
        let names = ["ac", "ac1", "", "", "", "gp", "mp", "pc"];
        for i in 0..NO_REGS {
            let value = machine.map(|m| format_value(m.reg[i])).unwrap_or_else(|| "-".into());
            let name = if names[i].is_empty() { String::new() } else { format!(" ({})", names[i]) };
            text.push_str(&format!("  reg[{}]{:<6} = {}\n", i, name, value));
        }
        text.push_str("\nVARIABLES (memoria de datos, base gp = 0)\n");
        if symbols.is_empty() {
            text.push_str("  (sin variables)\n");
        }
        for symbol in symbols {
            let value = machine
                .and_then(|m| m.d_mem.get(tm_address(symbol)))
                .map(|v| format_value(*v))
                .unwrap_or_else(|| "-".into());
            text.push_str(&format!(
                "  dMem[{:>3}]  {:<14} {:<6} = {}\n",
                tm_address(symbol),
                symbol.name,
                symbol.data_type.as_str(),
                value
            ));
        }
        text.push_str("\nTEMPORALES (base mp = 1023, hacia atrás)\n");
        match machine.and_then(|m| m.temp_floor.map(|floor| (m, floor))) {
            Some((machine, floor)) => {
                let top = DADDR_SIZE - 1;
                for addr in (floor..=top).rev() {
                    text.push_str(&format!(
                        "  dMem[{:>4}]  {:>5}(6)   = {}\n",
                        addr,
                        addr as i64 - top as i64,
                        format_value(machine.d_mem[addr])
                    ));
                }
            }
            None => text.push_str("  (aún no se ha usado ninguno)\n"),
        }
        if let Some(machine) = machine {
            text.push_str(&format!("\nInstrucciones ejecutadas: {}\n", machine.steps));
        }
        self.memory_view.buffer().set_text(&text);
    }

    // -------------------------------------------------------------- ejecución

    /// Carga el archivo .tm generado en la máquina TM (sin ejecutarlo).
    fn load_machine(&self) -> bool {
        self.finish_run();
        let (tm_path, tm_name, symbols) = match &*self.compiled.borrow() {
            Some(program) => (
                program.tm_path.clone(),
                file_name(&program.tm_path),
                program.symbols.clone(),
            ),
            None => return false,
        };
        let console = self.console.buffer();
        console.set_text("");
        let trace = self.trace_view.buffer();
        trace.set_text("");
        self.trace_lines.set(0);
        self.reset_history();
        let program = match std::fs::read_to_string(&tm_path) {
            Ok(text) => text,
            Err(error) => {
                append(&console, &format!("No se pudo leer {}: {}\n", tm_path.display(), error), Some("error"));
                return false;
            }
        };
        let mut machine = match TmMachine::load(&program) {
            Ok(machine) => machine,
            Err(error) => {
                append(&console, &format!("Error al cargar {}: {}\n", tm_name, error), Some("error"));
                return false;
            }
        };
        for symbol in &symbols {
            machine.var_names.insert(tm_address(symbol), symbol.name.clone());
        }
        append(
            &console,
            &format!(
                "TM: simulación de {} ({} instrucciones cargadas)\n",
                tm_name, machine.instruction_count
            ),
            Some("system"),
        );
        append(
            &trace,
            &format!("{:>6} │ {:<24} │ efecto\n", "paso", "instrucción"),
            Some("header"),
        );
        *self.machine.borrow_mut() = Some(machine);
        self.stop_button.set_sensitive(true);
        self.continue_button.set_sensitive(true);
        true
    }

    /// ▶ Ejecutar: carga el .tm y lo ejecuta hasta IN o HALT.
    pub fn start_run(&self) {
        if self.load_machine() {
            self.stepping.set(false);
            self.execute(MAX_STEPS);
        }
    }

    /// ⏭ Paso: ejecuta una sola instrucción (carga el programa si hace falta).
    pub fn step_once(&self) {
        if self.machine.borrow().is_none() && !self.load_machine() {
            return;
        }
        if self.input_entry.is_sensitive() {
            // La instrucción actual es IN: primero hay que escribir el dato.
            self.input_entry.grab_focus();
            return;
        }
        self.stepping.set(true);
        self.execute(1);
    }

    /// ⏩ Continuar: sigue ejecutando desde la instrucción actual.
    pub fn continue_execution(&self) {
        if self.machine.borrow().is_none() || self.input_entry.is_sensitive() {
            return;
        }
        self.stepping.set(false);
        self.execute(MAX_STEPS);
    }

    /// ⏮ Atrás: regresa una instrucción. La TM es determinista, así que se
    /// recarga el .tm y se vuelve a ejecutar hasta el paso anterior con los
    /// mismos datos de entrada; consola, traza y memoria quedan como estaban.
    pub fn step_back(&self) {
        let done = self.last_steps.get();
        if done == 0 || self.compiled.borrow().is_none() {
            self.status.set_markup("<b>Máquina TM</b> — no hay instrucciones ejecutadas para regresar.");
            return;
        }
        let inputs = self.inputs_log.borrow().clone();
        if !self.load_machine() {
            return;
        }
        *self.replay_inputs.borrow_mut() = inputs.into();
        self.stepping.set(true);
        self.execute(done - 1);
        self.replay_inputs.borrow_mut().clear();
    }

    fn reset_history(&self) {
        self.inputs_log.borrow_mut().clear();
        self.replay_inputs.borrow_mut().clear();
        self.last_steps.set(0);
    }

    /// Ejecuta hasta `max_steps` instrucciones registrando la traza.
    fn execute(&self, max_steps: u64) {
        let console = self.console.buffer();
        let mut machine_slot = self.machine.borrow_mut();
        let Some(machine) = machine_slot.as_mut() else {
            return;
        };

        let mut trace_text = String::new();
        let mut lines = self.trace_lines.get();
        let mut result = StepResult::Okay;
        let mut executed = 0;
        while executed < max_steps {
            let pc = machine.pc();
            let instruction = if pc < machine.i_mem.len() {
                machine.instruction_text(pc)
            } else {
                String::new()
            };
            result = machine.step();
            if result == StepResult::NeedInput {
                // Al retroceder, los datos ya escritos se vuelven a dar solos.
                if let Some(value) = self.replay_inputs.borrow_mut().pop_front() {
                    append(&console, &machine.take_output(), None);
                    ensure_newline(&console);
                    append(&console, "IN> ", Some("prompt"));
                    append(&console, &format!("{}\n", format_value(value)), Some("prompt"));
                    self.inputs_log.borrow_mut().push(value);
                    machine.provide_input(value);
                    continue;
                }
            }
            if matches!(result, StepResult::Okay | StepResult::Halt) {
                executed += 1;
                if lines < TRACE_LIMIT {
                    trace_text.push_str(&format!(
                        "{:>6} │ {:<24} │ {}\n",
                        machine.steps,
                        instruction.trim(),
                        machine.last_effect
                    ));
                    lines += 1;
                    if lines == TRACE_LIMIT {
                        trace_text.push_str("… traza truncada: se alcanzó el límite de líneas\n");
                    }
                }
            }
            if result != StepResult::Okay {
                break;
            }
        }
        self.trace_lines.set(lines);
        self.last_steps.set(machine.steps);
        append(&self.trace_view.buffer(), &trace_text, None);
        scroll_to_end(&self.trace_view);
        append(&console, &machine.take_output(), None);
        let symbols = self
            .compiled
            .borrow()
            .as_ref()
            .map(|p| p.symbols.clone())
            .unwrap_or_default();
        self.fill_memory_view(Some(machine), &symbols);
        self.highlight_instruction(Some(machine.pc()));

        match result {
            StepResult::Okay if max_steps < MAX_STEPS => {
                let pc = machine.pc();
                self.status.set_markup(&format!(
                    "<b>Máquina TM</b> — paso a paso: siguiente instrucción <tt>{}</tt>",
                    glib::markup_escape_text(machine.instruction_text(pc).trim())
                ));
            }
            StepResult::NeedInput => {
                ensure_newline(&console);
                append(&console, "IN> ", Some("prompt"));
                self.status.set_markup(&format!(
                    "<b>Máquina TM</b> — <span foreground=\"#3b8eea\">esperando dato para IN (instrucción {})</span>",
                    machine.pc()
                ));
                self.input_entry.set_sensitive(true);
                self.send_button.set_sensitive(true);
                self.input_entry.grab_focus();
            }
            StepResult::Halt => {
                ensure_newline(&console);
                append(
                    &console,
                    &format!("HALT: ejecución finalizada ({} instrucciones ejecutadas)\n", machine.steps),
                    Some("ok"),
                );
                self.status.set_markup("<b>Máquina TM</b> — ejecución finalizada (HALT).");
                drop(machine_slot);
                self.finish_run();
            }
            other => {
                let other = if other == StepResult::Okay { StepResult::StepLimit } else { other };
                ensure_newline(&console);
                let pc = machine.pc().saturating_sub(1);
                let at = if pc < machine.i_mem.len() {
                    machine.instruction_text(pc)
                } else {
                    String::new()
                };
                append(&console, &format!("{}\n  en: {}\n", other.describe(), at.trim()), Some("error"));
                self.status.set_markup(&format!(
                    "<b>Máquina TM</b> — <span foreground=\"#f44747\">{}</span>",
                    glib::markup_escape_text(other.describe())
                ));
                drop(machine_slot);
                self.finish_run();
            }
        }
    }

    fn submit_input(&self) {
        if self.machine.borrow().is_none() || !self.input_entry.is_sensitive() {
            return;
        }
        let raw = self.input_entry.text().to_string();
        let console = self.console.buffer();
        let value: f64 = match raw.trim().replace(',', ".").parse() {
            Ok(value) => value,
            Err(_) => {
                self.status.set_markup(&format!(
                    "<b>Máquina TM</b> — <span foreground=\"#f44747\">'{}' no es un número válido; escriba un valor numérico</span>",
                    glib::markup_escape_text(raw.trim())
                ));
                return;
            }
        };
        append(&console, &format!("{}\n", format_value(value)), Some("prompt"));
        self.input_entry.set_text("");
        self.input_entry.set_sensitive(false);
        self.send_button.set_sensitive(false);
        if let Some(machine) = self.machine.borrow_mut().as_mut() {
            machine.provide_input(value);
        }
        self.inputs_log.borrow_mut().push(value);
        if self.stepping.get() {
            self.execute(1);
        } else {
            self.execute(MAX_STEPS);
        }
    }

    fn stop(&self, message: &str) {
        if self.machine.borrow().is_none() {
            return;
        }
        let console = self.console.buffer();
        ensure_newline(&console);
        append(&console, &format!("{}\n", message), Some("error"));
        self.status.set_markup("<b>Máquina TM</b> — ejecución detenida.");
        self.finish_run();
    }

    fn stop_silently(&self) {
        self.finish_run();
    }

    fn finish_run(&self) {
        *self.machine.borrow_mut() = None;
        self.input_entry.set_sensitive(false);
        self.send_button.set_sensitive(false);
        self.stop_button.set_sensitive(false);
        self.continue_button.set_sensitive(false);
    }

    /// Resalta en el listado .tm la instrucción que se ejecutará a continuación.
    fn highlight_instruction(&self, pc: Option<usize>) {
        let buffer = self.tm_view.buffer();
        buffer.remove_tag_by_name("current", &buffer.start_iter(), &buffer.end_iter());
        let Some(line) = pc.and_then(|pc| self.tm_lines.borrow().get(&pc).copied()) else {
            return;
        };
        if let Some(start) = buffer.iter_at_line(line) {
            let mut end = start;
            end.forward_to_line_end();
            buffer.apply_tag_by_name("current", &start, &end);
            // scroll_to_mark espera a que el layout esté calculado (scroll_to_iter no).
            let mark = match buffer.mark("current-pc") {
                Some(mark) => {
                    buffer.move_mark(&mark, &start);
                    mark
                }
                None => buffer.create_mark(Some("current-pc"), &start, true),
            };
            self.tm_view.scroll_to_mark(&mark, 0.0, true, 0.0, 0.3);
        }
    }
}

fn append(buffer: &TextBuffer, text: &str, tag: Option<&str>) {
    let mut end = buffer.end_iter();
    match tag {
        Some(tag) => buffer.insert_with_tags_by_name(&mut end, text, &[tag]),
        None => buffer.insert(&mut end, text),
    }
}

fn scroll_to_end(view: &TextView) {
    let buffer = view.buffer();
    let mark = buffer.create_mark(None, &buffer.end_iter(), false);
    view.scroll_mark_onscreen(&mark);
    buffer.delete_mark(&mark);
}

fn ensure_newline(buffer: &TextBuffer) {
    let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
    if !text.is_empty() && !text.ends_with('\n') {
        append(buffer, "\n", None);
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
