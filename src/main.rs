//! Teseo · navegador de archivos de cristal para Hyprland, GNOME, KDE y otros escritorios.
//!
//! Doble panel para copiar y mover, vista rápida con Espacio, etiquetas
//! de colores, servidores SFTP, unidades de red, escáner de red y MQTT.

mod archivos;
mod carpetas;
mod config;
mod escaner;
mod espacio;
mod uso;
mod etiquetas;
mod formatear;
mod known_hosts;
mod mqtt;
mod panel;
mod papelera;
mod personalizar;
mod portal;
mod predeterminado;
mod selector;
mod red;
mod remoto;
mod servidores;
mod trabajos;
mod ui;
mod unidades;
mod vistarapida;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use panel::{Anfitrion, Panel, Ubic};
use trabajos::{Sitio, Tipo};

const ID: &str = "es.teseo.Teseo";
const CSS: &str = include_str!("estilo.css");

thread_local! {
    /// Portapapeles interno: de dónde, qué rutas y si es para mover.
    static PORTAPAPELES: RefCell<Option<(Sitio, Vec<String>, bool)>> = const { RefCell::new(None) };
}

fn main() -> glib::ExitCode {
    // `teseo --explorador-defecto=si|no`: lo mismo que el interruptor de Ajustes, desde la terminal.
    if let Some(a) = std::env::args().skip(1).find_map(|a| a.strip_prefix("--explorador-defecto=").map(String::from)) {
        let r = if a == "si" { predeterminado::activar() } else { predeterminado::desactivar() };
        let mut aj = config::cargar_ajustes();
        aj.explorador_defecto = predeterminado::activo();
        if std::path::Path::new(&config::dir().join("ajustes.toml")).exists() || aj.explorador_defecto {
            config::guardar_ajustes(&aj);
        }
        return match r {
            Ok(()) => glib::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("teseo: {e}");
                glib::ExitCode::FAILURE
            }
        };
    }
    // `teseo --portal`: backend de «Abrir/Guardar» y «Mostrar en la carpeta» (sin ventana principal).
    if std::env::args().skip(1).any(|a| a == "--portal") {
        return portal::ejecutar();
    }
    let app = gtk::Application::builder().application_id(ID).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(|app| {
        cargar_css();
        personalizar::iniciar();
        red::vigilar();
        atajos(app);
    });
    app.connect_activate(|app| {
        Ventana::nueva(app, None);
    });
    app.connect_open(|app, files, _| {
        for f in files {
            match f.path() {
                // Un archivo: se abre su carpeta con el archivo seleccionado (Mostrar en la carpeta).
                Some(p) if p.is_file() => {
                    if let Some(c) = p.parent() {
                        let v = Ventana::nueva(app, Some(c.to_path_buf()));
                        v.panel().mostrar_local(&p);
                    }
                }
                p => {
                    Ventana::nueva(app, p);
                }
            }
        }
    });
    app.run()
}

fn cargar_css() {
    let d = gdk::Display::default().expect("pantalla");
    let p = gtk::CssProvider::new();
    let propio = config::dir().join("estilo.css");
    let mut css = std::fs::read_to_string(&propio).unwrap_or_else(|_| CSS.to_string());
    css.push_str(escaner::CSS);
    css.push_str(mqtt::CSS);
    css.push_str(espacio::CSS);
    p.load_from_string(&css);
    gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_application_prefer_dark_theme(true);
        s.set_gtk_icon_theme_name(Some("Papirus-Dark"));
    }
}

fn atajos(app: &gtk::Application) {
    for (accion, teclas) in [
        ("win.copiar", &["<Ctrl>c"][..]),
        ("win.cortar", &["<Ctrl>x"]),
        ("win.pegar", &["<Ctrl>v"]),
        ("win.copiar-otro", &["F5"]),
        ("win.mover-otro", &["F6"]),
        ("win.renombrar", &["F2"]),
        ("win.papelera", &["Delete"]),
        ("win.borrar", &["<Shift>Delete"]),
        ("win.nueva-carpeta", &["<Ctrl><Shift>n", "F7"]),
        ("win.etiquetas", &["<Ctrl>t"]),
        ("win.copiar-ruta", &["<Ctrl><Shift>c"]),
        ("win.ocultos", &["<Ctrl>h"]),
        ("win.partir", &["F3", "<Ctrl>backslash", "<Ctrl>space"]),
        ("win.zoom-mas", &["<Ctrl>plus", "<Ctrl>KP_Add", "<Ctrl><Shift>equal"]),
        ("win.zoom-menos", &["<Ctrl>minus", "<Ctrl>KP_Subtract", "<Ctrl>underscore"]),
        ("win.zoom-normal", &["<Ctrl>0", "<Ctrl>KP_0"]),
        ("win.lista", &["<Ctrl>1"]),
        ("win.rejilla", &["<Ctrl>2"]),
        ("win.favorito", &["<Ctrl>d"]),
        ("win.buscar", &["<Ctrl>f"]),
        ("win.ruta", &["<Ctrl>l"]),
        ("win.recargar", &["<Ctrl>r"]),
        ("win.lateral", &["F9"]),
        ("win.paleta", &["<Ctrl>k", "<Ctrl>p"]),
        ("win.personalizar", &["<Ctrl>comma"]),
        ("win.todo", &["<Ctrl>a"]),
        ("win.igualar", &["<Ctrl>equal"]),
        ("win.intercambiar", &["<Ctrl>u"]),
        ("win.terminal", &["F4"]),
        ("win.atras", &["<Alt>Left"]),
        ("win.adelante", &["<Alt>Right"]),
        ("win.subir", &["<Alt>Up"]),
        ("win.casa", &["<Alt>Home"]),
        ("win.modo-archivos", &["<Ctrl><Alt>1"]),
        ("win.modo-escaner", &["<Ctrl><Alt>2"]),
        ("win.modo-mqtt", &["<Ctrl><Alt>3"]),
        ("win.modo-espacio", &["<Ctrl><Alt>4"]),
        ("win.servidor", &["<Ctrl><Shift>s"]),
        ("win.conectar-red", &["<Ctrl><Shift>m"]),
        ("win.nueva-ventana", &["<Ctrl>n"]),
        ("win.cerrar", &["<Ctrl>w", "<Ctrl>q"]),
    ] {
        app.set_accels_for_action(accion, teclas);
    }
}

struct Ventana {
    yo: Weak<Ventana>,
    win: gtk::ApplicationWindow,
    paneles: [Rc<Panel>; 2],
    activo: Cell<usize>,
    paned: gtk::Paned,
    pila: gtk::Stack,
    esp: RefCell<Option<gtk::Widget>>,
    p1_cargado: Cell<bool>,
    lateral_rev: gtk::Revealer,
    lateral: gtk::Box,
    vr: Rc<vistarapida::VistaRapida>,
    estado: RefCell<config::Estado>,
    dividido: Cell<bool>,
    btn_partir: gtk::Button,
    btn_ocultos: gtk::Button,
    modos: Vec<(String, gtk::Button)>,
    ancla: RefCell<Option<(gtk::Widget, f64, f64)>>,
    lugares: RefCell<Vec<(String, gtk::Button)>>,
    animando: Cell<u32>,
}

/// ¿Desenfoca el compositor lo que hay detrás de la ventana? Solo entonces se usa el
/// cristal translúcido; en los demás escritorios (GNOME, KDE…) el fondo es casi opaco
/// para que se lea bien. `TESEO_CRISTAL=1` o `=0` lo fuerza.
fn hay_cristal() -> bool {
    match std::env::var("TESEO_CRISTAL").ok().as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some(),
    }
}

impl Ventana {
    fn nueva(app: &gtk::Application, inicio: Option<PathBuf>) -> Rc<Ventana> {
        let estado = config::cargar_estado();
        panel::poner_zoom(estado.zoom);
        personalizar::aplicar();
        let win = gtk::ApplicationWindow::builder().application(app).title("Teseo").default_width(1320).default_height(820).build();
        win.add_css_class("teseo");
        win.set_icon_name(Some(ID));
        if !hay_cristal() {
            win.add_css_class("opaco");
        }
        // Minimizar y maximizar no pintan nada en Hyprland; en los demás escritorios, sí.
        let botones_ventana = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none();

        // Paneles.
        let casa = archivos::casa();
        let ruta_izq = inicio.clone().filter(|p| p.is_dir()).or_else(|| Some(PathBuf::from(&estado.izquierda)).filter(|p| p.is_dir())).unwrap_or(casa.clone());
        let ruta_der = Some(PathBuf::from(&estado.derecha)).filter(|p| p.is_dir()).unwrap_or(casa.clone());
        let p0 = Panel::new(0, Ubic::Local(ruta_izq));
        let p1 = Panel::new(1, Ubic::Local(ruta_der));
        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_start_child(Some(&p0.raiz));
        paned.set_end_child(Some(&p1.raiz));
        paned.set_resize_start_child(true);
        paned.set_resize_end_child(true);
        paned.set_shrink_start_child(false);
        paned.set_shrink_end_child(false);
        paned.set_wide_handle(true);
        paned.set_margin_end(10);
        paned.set_margin_bottom(10);

        // Modos: solo archivos al arrancar; escáner, MQTT y uso del disco se construyen bajo demanda.
        let pila = gtk::Stack::new();
        pila.set_hhomogeneous(false);
        pila.set_vhomogeneous(false);
        pila.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
        pila.set_transition_duration(280);
        pila.add_named(&paned, Some("archivos"));
        pila.set_hexpand(true);

        // Barra lateral.
        let lateral = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let sw = gtk::ScrolledWindow::new();
        sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        sw.set_child(Some(&lateral));
        sw.set_width_request(estado.ancho_lateral);
        let marco_lateral = gtk::Box::new(gtk::Orientation::Vertical, 0);
        marco_lateral.add_css_class("lateral");
        marco_lateral.append(&sw);
        sw.set_vexpand(true);
        let lateral_rev = gtk::Revealer::new();
        lateral_rev.set_transition_type(gtk::RevealerTransitionType::SlideRight);
        lateral_rev.set_transition_duration(240);
        lateral_rev.set_child(Some(&marco_lateral));
        lateral_rev.set_reveal_child(estado.lateral);
        // Que el hexpand de las barras de uso no ensanche la barra lateral.
        lateral_rev.set_hexpand(false);
        sw.set_hexpand(false);
        marco_lateral.set_hexpand(false);

        let cuerpo = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        cuerpo.append(&lateral_rev);
        // Asa para arrastrar el ancho de la barra lateral (doble clic = ancho por defecto).
        let asa_lat = gtk::Box::new(gtk::Orientation::Vertical, 0);
        asa_lat.add_css_class("asa-lateral");
        asa_lat.set_cursor_from_name(Some("col-resize"));
        asa_lat.set_tooltip_text(Some("Arrastra para cambiar el ancho de la barra lateral · doble clic: restablecer"));
        asa_lat.set_visible(estado.lateral);
        {
            let a = asa_lat.clone();
            lateral_rev.connect_reveal_child_notify(move |r| a.set_visible(r.reveals_child()));
        }
        {
            let ancho0 = Rc::new(Cell::new(0));
            let drag = gtk::GestureDrag::new();
            drag.set_button(1);
            let (sw2, a2, a0) = (sw.clone(), asa_lat.clone(), ancho0.clone());
            drag.connect_drag_begin(move |_, _, _| {
                a0.set(sw2.width().max(sw2.width_request()));
                a2.add_css_class("arrastrando");
            });
            let (sw2, a0) = (sw.clone(), ancho0.clone());
            drag.connect_drag_update(move |_, dx, _| {
                let n = (a0.get() as f64 + dx).round().clamp(160.0, 560.0) as i32;
                sw2.set_width_request(n);
            });
            let (sw2, a2) = (sw.clone(), asa_lat.clone());
            drag.connect_drag_end(move |_, _, _| {
                a2.remove_css_class("arrastrando");
                let mut e = config::cargar_estado();
                e.ancho_lateral = (sw2.width_request() - personalizar::ancho_extra()).clamp(160, 560);
                config::guardar_estado(&e);
            });
            asa_lat.add_controller(drag);
            let clic = gtk::GestureClick::new();
            let sw2 = sw.clone();
            clic.connect_pressed(move |g, n, _, _| {
                if n == 2 {
                    g.set_state(gtk::EventSequenceState::Claimed);
                    let mut e = config::cargar_estado();
                    e.ancho_lateral = 230;
                    config::guardar_estado(&e);
                    sw2.set_width_request(230 + personalizar::ancho_extra());
                }
            });
            asa_lat.add_controller(clic);
        }
        cuerpo.append(&asa_lat);
        cuerpo.append(&pila);

        // Cabecera propia. En Hyprland, sin minimizar ni maximizar (no pintan nada); en
        // los demás escritorios sí se muestran.
        let cab = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        cab.add_css_class("cabecera");
        let marca = ui::etiqueta("", "marca");
        marca.set_markup("TESEO<span foreground='#b4befe'>·</span>");
        let b_lateral = ui::boton("\u{f0c9}", "Barra lateral (F9)");
        cab.append(&b_lateral);
        cab.append(&marca);
        let mut modos = Vec::new();
        let modos_caja = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        for (n, g, t) in [("archivos", "\u{f07b}", "Archivos"), ("escaner", "\u{f012}", "Escáner de red"), ("mqtt", "\u{f1eb}", "MQTT"), ("espacio", "\u{f200}", "Uso del disco")] {
            let b = gtk::Button::new();
            b.add_css_class("boton");
            let f = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            f.append(&ui::nf(g));
            f.append(&ui::etiqueta(t, ""));
            b.set_child(Some(&f));
            b.set_action_name(Some(&format!("win.modo-{n}")));
            modos_caja.append(&b);
            modos.push((n.to_string(), b));
        }
        let modos_scroll = gtk::ScrolledWindow::new();
        modos_scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        modos_scroll.set_propagate_natural_width(true);
        modos_scroll.set_child(Some(&modos_caja));
        let marco_modos = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        marco_modos.add_css_class("migas");
        marco_modos.set_margin_start(6);
        marco_modos.append(&modos_scroll);
        cab.append(&marco_modos);
        let hueco = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        hueco.set_hexpand(true);
        cab.append(&hueco);
        let b_paleta = ui::boton("\u{f120}", "Paleta de órdenes (Ctrl+K)");
        b_paleta.set_action_name(Some("win.paleta"));
        let b_personalizar = ui::boton("\u{f013}", "Personalizar (Ctrl+,)");
        b_personalizar.set_action_name(Some("win.personalizar"));
        let b_carpeta = ui::boton("\u{f0257}", "Nueva carpeta (Ctrl+Mayús+N)");
        b_carpeta.set_action_name(Some("win.nueva-carpeta"));
        let btn_ocultos = ui::boton("\u{f070}", "Archivos ocultos (Ctrl+H)");
        btn_ocultos.set_action_name(Some("win.ocultos"));
        let btn_partir = ui::boton("\u{fb3f}", "Pantalla partida (F3 · Ctrl+Espacio)");
        btn_partir.set_action_name(Some("win.partir"));
        let b_cerrar = ui::boton("\u{f00d}", "Cerrar (Ctrl+W)");
        b_cerrar.set_action_name(Some("win.cerrar"));
        for b in [&b_paleta, &b_personalizar, &b_carpeta, &btn_ocultos, &btn_partir] {
            cab.append(b);
        }
        if botones_ventana {
            let b_min = ui::boton("\u{f2d1}", "Minimizar");
            let w = win.downgrade();
            b_min.connect_clicked(move |_| {
                if let Some(w) = w.upgrade() {
                    w.minimize();
                }
            });
            let b_max = ui::boton(if win.is_maximized() { "\u{f2d2}" } else { "\u{f2d0}" }, "Maximizar");
            let w = win.downgrade();
            b_max.connect_clicked(move |_| {
                if let Some(w) = w.upgrade() {
                    if w.is_maximized() {
                        w.unmaximize();
                    } else {
                        w.maximize();
                    }
                }
            });
            let bm = b_max.downgrade();
            win.connect_maximized_notify(move |w| {
                let Some(b) = bm.upgrade() else { return };
                let max = w.is_maximized();
                b.set_child(Some(&ui::nf(if max { "\u{f2d2}" } else { "\u{f2d0}" })));
                b.set_tooltip_text(Some(if max { "Restaurar" } else { "Maximizar" }));
            });
            b_min.add_css_class("ventana");
            b_max.add_css_class("ventana");
            cab.append(&b_min);
            cab.append(&b_max);
        }
        cab.append(&b_cerrar);
        let asa = gtk::WindowHandle::new();
        asa.set_child(Some(&cab));
        win.set_titlebar(Some(&asa));

        // Capa: avisos, trabajos y vista rápida por encima.
        let capa = gtk::Overlay::new();
        capa.set_child(Some(&cuerpo));
        let avisos = gtk::Box::new(gtk::Orientation::Vertical, 6);
        avisos.set_halign(gtk::Align::Center);
        avisos.set_valign(gtk::Align::End);
        avisos.set_can_target(false);
        capa.add_overlay(&avisos);
        let caja_trabajos = gtk::Box::new(gtk::Orientation::Vertical, 8);
        caja_trabajos.add_css_class("trabajos");
        caja_trabajos.set_halign(gtk::Align::End);
        caja_trabajos.set_valign(gtk::Align::End);
        capa.add_overlay(&caja_trabajos);
        let vr = vistarapida::VistaRapida::new(&capa);
        win.set_child(Some(&capa));
        ui::registrar_capa(&capa, &avisos);
        trabajos::registrar(&caja_trabajos);

        let v = Rc::new_cyclic(|yo| Ventana {
            yo: yo.clone(),
            win: win.clone(),
            paneles: [p0.clone(), p1.clone()],
            activo: Cell::new(0),
            paned,
            pila,
            esp: RefCell::new(None),
            p1_cargado: Cell::new(estado.dividido),
            lateral_rev,
            lateral,
            vr,
            estado: RefCell::new(estado.clone()),
            dividido: Cell::new(false),
            btn_partir,
            btn_ocultos,
            modos,
            ancla: RefCell::new(None),
            lugares: RefCell::new(Vec::new()),
            animando: Cell::new(0),
        });
        let anf: Rc<dyn Anfitrion> = v.clone();
        for (i, p) in v.paneles.iter().enumerate() {
            p.poner_anfitrion(Rc::downgrade(&anf));
            p.ocultos.set(estado.ocultos);
            p.poner_rejilla(estado.rejilla);
            if i == 0 || estado.dividido {
                p.recargar();
            }
        }
        v.marcar_ocultos();
        v.poner_modo("archivos");

        let w = v.yo.clone();
        b_lateral.connect_clicked(move |_| {
            if let Some(v) = w.upgrade() {
                v.alternar_lateral();
            }
        });
        // Volver a registrar la capa al cambiar de ventana.
        let (c2, a2, t2) = (capa.clone(), avisos.clone(), caja_trabajos.clone());
        win.connect_is_active_notify(move |w| {
            if w.is_active() {
                ui::registrar_capa(&c2, &a2);
                trabajos::registrar(&t2);
            }
        });
        let w = v.yo.clone();
        win.connect_close_request(move |_| {
            if let Some(v) = w.upgrade() {
                v.guardar_estado();
                v.vr.cerrar();
                if let Some(esp) = v.esp.borrow().as_ref() {
                    espacio::cerrar(esp);
                }
                let win = v.win.clone();
                glib::idle_add_local_once(move || unsafe {
                    let _ = win.steal_data::<Rc<Ventana>>("ventana");
                });
            }
            glib::Propagation::Proceed
        });

        v.acciones();
        v.teclas();
        v.construir_lateral();
        let w = v.yo.clone();
        let refrescar = move || {
            if let Some(v) = w.upgrade() {
                v.construir_lateral();
            }
        };
        let r2 = refrescar.clone();
        red::al_cambiar(move || r2());
        let r3 = refrescar.clone();
        servidores::al_cambiar(move || r3());
        etiquetas::al_cambiar(refrescar);

        v.panel_enfocado(0);
        if estado.dividido {
            v.partir(true, false);
        } else {
            p1.raiz.set_visible(false);
        }
        personalizar::preparar_ventana(win.upcast_ref());
        win.present();
        let p = p0.clone();
        glib::idle_add_local_once(move || p.enfocar_vista());
        v.guion_de_prueba();
        // La ventana mantiene vivo su estado hasta que se cierra.
        unsafe {
            win.set_data("ventana", v.clone());
        }
        v
    }

    /// TESEO_PRUEBA="partir;ir:/ruta;sel:nombre;etiqueta:Nombre;vista-rapida;…": ejecuta
    /// pasos cada 900 ms al arrancar (para comprobar la interfaz sin ratón).
    /// `espacio:/ruta` analiza esa ruta en el uso del disco y `espacio-<orden>`
    /// pasa la orden a esa vista (ver `espacio::prueba`).
    fn guion_de_prueba(&self) {
        let Ok(guion) = std::env::var("TESEO_PRUEBA") else { return };
        let pasos: Vec<String> = guion.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let w = self.yo.clone();
        let i = Rc::new(Cell::new(0usize));
        glib::timeout_add_local(Duration::from_millis(900), move || {
            let Some(v) = w.upgrade() else { return glib::ControlFlow::Break };
            let Some(p) = pasos.get(i.get()) else { return glib::ControlFlow::Break };
            i.set(i.get() + 1);
            if let Some(r) = p.strip_prefix("ir:") {
                v.panel().ir_a_texto(r);
            } else if let Some(n) = p.strip_prefix("sel:") {
                let pn = v.panel();
                for k in 0..pn.n() {
                    if pn.entrada(k).is_some_and(|e| e.nombre == n) {
                        pn.sel.select_item(k, true);
                        pn.desplazar_a(k);
                    }
                }
            } else if let Some(n) = p.strip_prefix("etiqueta:") {
                // Pone o quita la etiqueta `n` a la selección, como el menú de etiquetas.
                let rutas: Vec<String> = v.panel().seleccionadas().into_iter().map(|e| e.ruta).collect();
                etiquetas::alternar(&rutas, n);
            } else if let Some(n) = p.strip_prefix("panel:") {
                v.panel_enfocado(n.parse().unwrap_or(0));
            } else if let Some(t) = p.strip_prefix("filtro:") {
                v.panel().mostrar_filtro(t);
            } else if let Some(r) = p.strip_prefix("mqtt:") {
                let (broker, pagina) = r.rsplit_once(':').unwrap_or((r, "explorador"));
                v.poner_modo("mqtt");
                mqtt::prueba_automatica(broker, pagina);
            } else if let Some(r) = p.strip_prefix("espacio:") {
                v.poner_modo("espacio");
                if let Some(esp) = v.esp.borrow().as_ref() {
                    espacio::analizar(esp, PathBuf::from(r));
                }
            } else if let Some(o) = p.strip_prefix("espacio-") {
                v.asegurar_modo("espacio");
                if let Some(esp) = v.esp.borrow().as_ref() {
                    espacio::prueba(esp, o);
                }
            } else if let Some(ruta) = p.strip_prefix("captura:") {
                v.capturar(ruta);
            } else if p == "siguiente" {
                v.vr.mover(v.panel(), 1, false);
            } else {
                ActionGroupExt::activate_action(&v.win, p, None);
            }
            glib::ControlFlow::Continue
        });
    }

    /// Guarda en `ruta` (PNG) la ventana tal como la pinta GTK: para las pruebas en
    /// escritorios que no dejan hacer capturas desde fuera.
    fn capturar(&self, ruta: &str) {
        let (an, al) = (self.win.width(), self.win.height());
        let pintable = gtk::WidgetPaintable::new(Some(&self.win));
        let foto = gtk::Snapshot::new();
        gtk::gdk::prelude::PaintableExt::snapshot(&pintable, &foto, an as f64, al as f64);
        let (Some(nodo), Some(r)) = (foto.to_node(), self.win.native().and_then(|n| n.renderer())) else { return };
        let textura = r.render_texture(&nodo, Some(&gtk::graphene::Rect::new(0.0, 0.0, an as f32, al as f32)));
        if let Err(e) = textura.save_to_png(ruta) {
            eprintln!("captura: {e}");
        }
    }

    fn panel(&self) -> &Rc<Panel> {
        &self.paneles[self.activo.get()]
    }

    fn otro(&self) -> &Rc<Panel> {
        &self.paneles[1 - self.activo.get()]
    }

    /// Ctrl+ / Ctrl- / Ctrl+0: tamaño de iconos, letra y filas de los paneles.
    fn cambiar_zoom(&self, paso: Option<i32>) {
        let nuevo = match paso {
            Some(d) => panel::zoom_nivel() + d,
            None => 0,
        }
        .clamp(panel::ZOOM_MIN, panel::ZOOM_MAX);
        if nuevo == panel::zoom_nivel() && paso.is_some() {
            ui::aviso(if nuevo > 0 { "Tamaño máximo" } else { "Tamaño mínimo" });
            return;
        }
        panel::poner_zoom(nuevo);
        personalizar::aplicar();
        for p in &self.paneles {
            p.aplicar_zoom();
        }
        ui::aviso(&format!("Tamaño {} %", (panel::escala() * 100.0).round() as i32));
        self.guardar_estado();
    }

    fn guardar_estado(&self) {
        let mut e = self.estado.borrow_mut();
        e.dividido = self.dividido.get();
        e.ocultos = self.paneles[0].ocultos.get();
        e.rejilla = self.paneles[0].en_rejilla.get();
        e.lateral = self.lateral_rev.reveals_child();
        e.zoom = panel::zoom_nivel();
        if let Some(sw) = self.lateral.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>() {
            // ancho que dejó el usuario arrastrando el asa (sin el extra del modo respiro)
            if sw.width_request() > 0 {
                e.ancho_lateral = (sw.width_request() - personalizar::ancho_extra()).clamp(160, 560);
            }
        }
        for (i, p) in self.paneles.iter().enumerate() {
            if let Ubic::Local(r) = p.ubic() {
                let s = r.to_string_lossy().into_owned();
                if i == 0 {
                    e.izquierda = s;
                } else {
                    e.derecha = s;
                }
            }
        }
        config::guardar_estado(&e);
    }

    // ── Modos y pantalla partida ────────────────────────────────────

    fn asegurar_modo(&self, m: &str) {
        if self.pila.child_by_name(m).is_some() {
            return;
        }
        let w: gtk::Widget = match m {
            "escaner" => escaner::vista(),
            "mqtt" => mqtt::vista(),
            "espacio" => {
                let esp = espacio::vista();
                let (w1, w2) = (self.yo.clone(), self.yo.clone());
                espacio::conectar(
                    &esp,
                    move |ruta| {
                        if let Some(v) = w1.upgrade() {
                            v.poner_modo("archivos");
                            v.panel().mostrar_local(&ruta);
                        }
                    },
                    move || match w2.upgrade()?.panel().ubic() {
                        Ubic::Local(p) => Some(p),
                        _ => None,
                    },
                );
                *self.esp.borrow_mut() = Some(esp.clone());
                esp
            }
            _ => return,
        };
        w.set_margin_end(10);
        w.set_margin_bottom(10);
        self.pila.add_named(&w, Some(m));
    }

    fn poner_modo(&self, m: &str) {
        self.asegurar_modo(m);
        self.pila.set_visible_child_name(m);
        for (n, b) in &self.modos {
            if n == m {
                b.add_css_class("activo");
            } else {
                b.remove_css_class("activo");
            }
        }
        let archivos = m == "archivos";
        self.btn_partir.set_visible(archivos);
        self.btn_ocultos.set_visible(archivos);
        if archivos {
            self.panel().enfocar_vista();
        }
    }

    fn en_archivos(&self) -> bool {
        self.pila.visible_child_name().as_deref() == Some("archivos")
    }

    /// Parte o junta la pantalla con una animación propia del divisor.
    fn partir(&self, si: bool, animar: bool) {
        if si == self.dividido.get() && animar {
            return;
        }
        self.dividido.set(si);
        if si {
            self.btn_partir.add_css_class("activo");
        } else {
            self.btn_partir.remove_css_class("activo");
        }
        let total = if self.paned.width() > 0 { self.paned.width() } else { 800 };
        let fin = total / 2;
        let p1 = self.paneles[1].raiz.clone();
        let paned = self.paned.clone();
        let turno = self.animando.get() + 1;
        self.animando.set(turno);
        if !animar {
            p1.set_visible(si);
            if si {
                if !self.p1_cargado.replace(true) {
                    self.paneles[1].recargar();
                }
                let pd = paned.clone();
                glib::idle_add_local_once(move || pd.set_position(pd.width() / 2));
            } else {
                self.paneles[1].pausar_vigilancia();
                self.p1_cargado.set(false);
            }
            return;
        }
        let (desde, hasta) = if si { (total, fin) } else { (paned.position(), total) };
        if si {
            p1.set_visible(true);
            p1.set_opacity(0.0);
            paned.set_position(desde);
        }
        let inicio = Rc::new(Cell::new(None::<i64>));
        let w = self.yo.clone();
        paned.add_tick_callback(move |pd, reloj| {
            let Some(v) = w.upgrade() else { return glib::ControlFlow::Break };
            if v.animando.get() != turno {
                return glib::ControlFlow::Break;
            }
            let t0 = inicio.get().unwrap_or(reloj.frame_time());
            inicio.set(Some(t0));
            let t = ((reloj.frame_time() - t0) as f64 / 340_000.0).min(1.0);
            // Curva con un pequeño rebote al final.
            let e = 1.0 - (1.0 - t).powi(3) * (1.0 - 1.6 * t * (1.0 - t));
            let pos = desde as f64 + (hasta - desde) as f64 * e;
            pd.set_position(pos as i32);
            p1.set_opacity(if si { e.clamp(0.0, 1.0) } else { (1.0 - e).clamp(0.0, 1.0) });
            if t >= 1.0 {
                if !si {
                    p1.set_visible(false);
                    v.panel_enfocado(0);
                }
                p1.set_opacity(1.0);
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        if si {
            // El panel nuevo abre la misma carpeta si no tenía ninguna útil.
            let otro = &self.paneles[1];
            if matches!(otro.ubic(), Ubic::Local(ref p) if p == &archivos::casa())
                && let Ubic::Local(p) = self.paneles[0].ubic()
            {
                otro.ir_local(p);
            } else if !self.p1_cargado.get() {
                otro.recargar();
            }
            self.p1_cargado.set(true);
        } else {
            self.paneles[1].pausar_vigilancia();
            self.p1_cargado.set(false);
        }
        self.panel_enfocado(self.activo.get());
    }

    fn alternar_lateral(&self) {
        self.lateral_rev.set_reveal_child(!self.lateral_rev.reveals_child());
    }

    fn marcar_ocultos(&self) {
        let on = self.paneles[0].ocultos.get();
        if let Some(l) = self.btn_ocultos.child().and_downcast::<gtk::Label>() {
            l.set_text(if on { "\u{f06e}" } else { "\u{f070}" });
        }
        if on {
            self.btn_ocultos.add_css_class("activo");
        } else {
            self.btn_ocultos.remove_css_class("activo");
        }
    }

    // ── Barra lateral ───────────────────────────────────────────────

    fn construir_lateral(&self) {
        let l = &self.lateral;
        while let Some(h) = l.first_child() {
            l.remove(&h);
        }
        self.lugares.borrow_mut().clear();
        let casa = archivos::casa();
        let seccion = |t: &str| {
            let s = ui::etiqueta(t, "seccion");
            s.set_xalign(0.0);
            l.append(&s);
        };

        seccion("LUGARES");
        let especiales = [
            (glib::UserDirectory::Desktop, "\u{f108}", "Escritorio"),
            (glib::UserDirectory::Documents, "\u{f02d}", "Documentos"),
            (glib::UserDirectory::Downloads, "\u{f019}", "Descargas"),
            (glib::UserDirectory::Pictures, "\u{f03e}", "Imágenes"),
            (glib::UserDirectory::Music, "\u{f001}", "Música"),
            (glib::UserDirectory::Videos, "\u{f03d}", "Vídeos"),
        ];
        l.append(&self.lugar("\u{f015}", "#cba6f7", "Inicio", casa.clone()));
        for (d, g, n) in especiales {
            if let Some(p) = glib::user_special_dir(d)
                && p != casa
                && p.is_dir()
            {
                l.append(&self.lugar(g, "#89b4fa", n, p));
            }
        }
        for extra in ["Proyectos", "rust"] {
            let p = casa.join(extra);
            if p.is_dir() {
                l.append(&self.lugar("\u{f121}", "#94e2d5", extra, p));
            }
        }
        l.append(&self.lugar_papelera());

        let favs = self.estado.borrow().favoritos.clone();
        if !favs.is_empty() {
            seccion("FAVORITOS");
            for f in favs {
                let p = PathBuf::from(&f);
                let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(f.clone());
                let b = self.lugar("\u{f005}", "#f9e2af", &n, p);
                let gc = gtk::GestureClick::builder().button(3).build();
                let w = self.yo.clone();
                gc.connect_pressed(move |_, _, _, _| {
                    if let Some(v) = w.upgrade() {
                        v.estado.borrow_mut().favoritos.retain(|x| x != &f);
                        v.guardar_estado();
                        v.construir_lateral();
                        ui::aviso("Quitado de favoritos");
                    }
                });
                b.add_controller(gc);
                l.append(&b);
            }
        }

        seccion("DISPOSITIVOS");
        l.append(&self.lugar_uso("\u{f0a0}", "#fab387", "Sistema", Path::new("/"), None));
        for m in gio::VolumeMonitor::get().mounts() {
            let raiz = m.root();
            if raiz.uri_scheme().as_deref() != Some("file") {
                continue;
            }
            let Some(p) = raiz.path() else { continue };
            if p == Path::new("/") {
                continue;
            }
            l.append(&self.lugar_uso("\u{f287}", "#a6e3a1", &m.name(), &p, Some(m.clone())));
        }

        seccion("RED");
        let montados = red::montajes();
        for m in &montados {
            let Some(p) = m.root().path() else { continue };
            let b = self.lugar_uso("\u{f0c2}", "#89dceb", &m.name(), &p, Some(m.clone()));
            l.append(&b);
        }
        for lr in red::lugares() {
            let ya = montados.iter().any(|m| m.root().uri().trim_end_matches('/') == lr.uri.trim_end_matches('/'));
            if ya {
                continue;
            }
            let b = self.boton_lateral("\u{f0c1}", "#89dceb", &lr.nombre, &lr.uri);
            let (w, l2) = (self.yo.clone(), lr.clone());
            b.connect_clicked(move |_| {
                if let Some(v) = w.upgrade() {
                    red::abrir_lugar(&l2, Rc::downgrade(v.panel()));
                }
            });
            let gc = gtk::GestureClick::builder().button(3).build();
            let uri = lr.uri.clone();
            gc.connect_pressed(move |_, _, _, _| {
                let u = uri.clone();
                ui::confirmar("¿Olvidar este lugar?", &u.clone(), "Olvidar", move || {
                    red::olvidar(&u);
                    ui::aviso("Lugar olvidado");
                });
            });
            b.add_controller(gc);
            l.append(&b);
        }
        let b = self.boton_lateral("\u{f067}", "#9399b2", "Conectar…", "SMB, FTP, WebDAV, NFS");
        b.set_action_name(Some("win.conectar-red"));
        l.append(&b);

        seccion("SERVIDORES");
        for s in remoto::cargar_servidores() {
            let on = servidores::conectado(&s);
            let caja = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            let color = if s.color.is_empty() { "#a6e3a1".to_string() } else { s.color.clone() };
            let b = self.boton_lateral(if on { "\u{f233}" } else { "\u{f473}" }, &color, &s.titulo(), &format!("{}@{}", s.usuario, s.host));
            b.set_hexpand(true);
            let (w, s2) = (self.yo.clone(), s.clone());
            b.connect_clicked(move |_| {
                if let Some(v) = w.upgrade() {
                    v.poner_modo("archivos");
                    // Si no hay pantalla partida, el servidor se abre a la derecha.
                    if !v.dividido.get() {
                        v.partir(true, true);
                        v.panel_enfocado(1);
                    }
                    servidores::conectar(s2.clone(), v.panel());
                }
            });
            caja.append(&b);
            let ed = ui::boton(if on { "\u{f127}" } else { "\u{f044}" }, if on { "Desconectar" } else { "Editar" });
            ed.add_css_class("mini");
            ed.set_valign(gtk::Align::Center);
            let (w, s3) = (self.yo.clone(), s.clone());
            ed.connect_clicked(move |_| {
                if servidores::conectado(&s3) {
                    servidores::desconectar(&s3);
                } else if let Some(v) = w.upgrade() {
                    servidores::dialogo(Some(s3.clone()), Rc::downgrade(v.panel()));
                }
            });
            caja.append(&ed);
            l.append(&caja);
        }
        let b = self.boton_lateral("\u{f067}", "#9399b2", "Nuevo servidor…", "SFTP con usuario y contraseña");
        b.set_action_name(Some("win.servidor"));
        l.append(&b);

        seccion("ETIQUETAS");
        for e in etiquetas::todas() {
            let b = gtk::Button::new();
            b.add_css_class("lugar");
            let f = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let c = etiquetas::circulo(&e.color, 12);
            c.set_margin_start(4);
            c.set_margin_end(4);
            f.append(&c);
            let n = ui::etiqueta(&e.nombre, "nombre");
            n.set_xalign(0.0);
            n.set_hexpand(true);
            f.append(&n);
            let cuantos = etiquetas::rutas_con(&e.nombre).len();
            if cuantos > 0 {
                f.append(&ui::etiqueta(&cuantos.to_string(), "extra"));
            }
            b.set_child(Some(&f));
            let (w, nombre) = (self.yo.clone(), e.nombre.clone());
            b.connect_clicked(move |_| {
                if let Some(v) = w.upgrade() {
                    v.poner_modo("archivos");
                    v.panel().ir(Ubic::Etiqueta(nombre.clone()));
                }
            });
            self.lugares.borrow_mut().push((format!("etq:{}", e.nombre), b.clone()));
            l.append(&b);
        }
        let b = self.boton_lateral("\u{f02c}", "#9399b2", "Gestionar…", "Colores y nombres");
        b.connect_clicked(move |b| {
            let p = etiquetas::popover(Vec::new());
            p.set_parent(b);
            p.connect_closed(|p| {
                let p = p.clone();
                glib::idle_add_local_once(move || p.unparent());
            });
            p.popup();
        });
        l.append(&b);

        seccion("HERRAMIENTAS");
        let b = self.boton_lateral("\u{f012}", "#f38ba8", "Escáner de red", "Equipos y puertos");
        b.set_action_name(Some("win.modo-escaner"));
        l.append(&b);
        let b = self.boton_lateral("\u{f1eb}", "#f9e2af", "MQTT", "Ver y controlar");
        b.set_action_name(Some("win.modo-mqtt"));
        l.append(&b);
        let b = self.boton_lateral("\u{f200}", "#cba6f7", "Uso del disco", "Qué ocupa espacio");
        b.set_action_name(Some("win.modo-espacio"));
        l.append(&b);
        let b = self.boton_lateral("\u{f0c7}", "#fab387", "Formatear unidad", "USB y tarjetas");
        b.set_action_name(Some("win.formatear"));
        l.append(&b);
        self.marcar_lugar();
    }

    fn boton_lateral(&self, glifo: &str, color: &str, nombre: &str, extra: &str) -> gtk::Button {
        ui::boton_lugar(glifo, color, nombre, extra)
    }

    /// La papelera en la barra lateral: abre su vista y, al soltar archivos encima,
    /// los manda a ella.
    fn lugar_papelera(&self) -> gtk::Button {
        let b = self.boton_lateral("\u{f1f8}", "#9399b2", "Papelera", "");
        let w = self.yo.clone();
        b.connect_clicked(move |_| {
            if let Some(v) = w.upgrade() {
                v.poner_modo("archivos");
                v.panel().ir(Ubic::Papelera);
            }
        });
        let gc = gtk::GestureClick::builder().button(2).build();
        let w = self.yo.clone();
        gc.connect_pressed(move |_, _, _, _| {
            if let Some(v) = w.upgrade() {
                if !v.dividido.get() {
                    v.partir(true, true);
                }
                v.otro().ir(Ubic::Papelera);
            }
        });
        b.add_controller(gc);
        let dt = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::MOVE | gdk::DragAction::COPY);
        let w = self.yo.clone();
        dt.connect_drop(move |_, v, _, _| {
            let Ok(fl) = v.get::<gdk::FileList>() else { return false };
            let rutas: Vec<String> = fl.files().iter().filter_map(|f| f.path()).map(|p| p.to_string_lossy().into_owned()).collect();
            if let Some(v) = w.upgrade() {
                v.a_la_papelera(&rutas);
            }
            true
        });
        b.add_controller(dt);
        self.lugares.borrow_mut().push(("papelera".into(), b.clone()));
        b
    }

    /// Manda rutas locales a la papelera y recarga los paneles.
    fn a_la_papelera(&self, rutas: &[String]) {
        if rutas.is_empty() {
            return;
        }
        let mut fallos = 0;
        for r in rutas {
            if papelera::esta_en_papelera(Path::new(r)) {
                continue;
            }
            if archivos::a_papelera(Path::new(r)).is_err() {
                fallos += 1;
            }
        }
        let que = if rutas.len() == 1 {
            format!("«{}»", Path::new(&rutas[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        } else {
            format!("{} elementos", rutas.len())
        };
        if fallos > 0 {
            ui::aviso_error(&format!("{fallos} no se pudieron mandar a la papelera (Mayús+Supr para borrarlos)"));
        } else {
            ui::aviso(&format!("{que} a la papelera"));
        }
        for p in &self.paneles {
            p.recargar();
        }
    }

    fn lugar(&self, glifo: &str, color: &str, nombre: &str, ruta: PathBuf) -> gtk::Button {
        let b = self.boton_lateral(glifo, color, nombre, "");
        self.enlazar_lugar(&b, ruta);
        b
    }

    fn enlazar_lugar(&self, b: &gtk::Button, ruta: PathBuf) {
        let w = self.yo.clone();
        let r2 = ruta.clone();
        b.connect_clicked(move |_| {
            if let Some(v) = w.upgrade() {
                v.poner_modo("archivos");
                v.panel().ir_local(&r2);
            }
        });
        // Clic central: abrir en el otro panel.
        let gc = gtk::GestureClick::builder().button(2).build();
        let w = self.yo.clone();
        let r3 = ruta.clone();
        gc.connect_pressed(move |_, _, _, _| {
            if let Some(v) = w.upgrade() {
                if !v.dividido.get() {
                    v.partir(true, true);
                }
                v.otro().ir_local(&r3);
            }
        });
        b.add_controller(gc);
        // Soltar archivos sobre un lugar: copiarlos allí.
        let dt = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
        let r4 = ruta.to_string_lossy().into_owned();
        dt.connect_drop(move |t, v, _, _| {
            let Ok(fl) = v.get::<gdk::FileList>() else { return false };
            let rutas: Vec<String> = fl.files().iter().filter_map(|f| f.path()).map(|p| p.to_string_lossy().into_owned()).collect();
            let mover = t.current_event_state().contains(gdk::ModifierType::SHIFT_MASK);
            trabajos::lanzar(if mover { Tipo::Mover } else { Tipo::Copiar }, Sitio::Local, rutas, Sitio::Local, r4.clone(), || {});
            true
        });
        b.add_controller(dt);
        self.lugares.borrow_mut().push((ruta.to_string_lossy().into_owned(), b.clone()));
    }

    fn lugar_uso(&self, glifo: &str, color: &str, nombre: &str, ruta: &Path, montaje: Option<gio::Mount>) -> gtk::Widget {
        let fila = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let b = gtk::Button::new();
        b.add_css_class("lugar");
        b.set_hexpand(true);
        let f = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let i = ui::etiqueta("", "icono");
        i.set_markup(&format!("<span foreground='{color}'>{glifo}</span>"));
        f.append(&i);
        let t = gtk::Box::new(gtk::Orientation::Vertical, 0);
        t.set_hexpand(true);
        let n = ui::etiqueta(nombre, "nombre");
        n.set_xalign(0.0);
        n.set_ellipsize(gtk::pango::EllipsizeMode::End);
        t.append(&n);
        // Formato de la unidad junto al nombre; el aviso y el botón de escritura solo para las
        // unidades montadas (USB, tarjetas…), nunca para «Sistema».
        let info = unidades::info(ruta);
        let es_unidad = montaje.is_some() && ruta != Path::new("/");
        if let Some(i) = &info {
            let fila_nombre = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            t.remove(&n);
            n.set_hexpand(false);
            fila_nombre.append(&n);
            let fmt = ui::etiqueta(&i.formato, "extra");
            fmt.add_css_class("formato");
            fmt.set_valign(gtk::Align::Center);
            fmt.set_tooltip_text(Some(&format!("{} · {} ({})", i.formato, i.montaje.origen, i.montaje.tipo)));
            fila_nombre.append(&fmt);
            t.append(&fila_nombre);
        }
        let espacio = archivos::espacio(ruta).filter(|(_, total)| *total > 0);
        if let Some((libre, total)) = espacio {
            let e = ui::etiqueta(&format!("{} libres de {}", archivos::tam_humano(libre), archivos::tam_humano(total)), "extra");
            e.set_xalign(0.0);
            t.append(&e);
        }
        let info = info.filter(|_| es_unidad);
        // Clic derecho en una unidad: formatearla.
        if let Some(i) = info.as_ref().filter(|i| i.montaje.origen.starts_with("/dev/")) {
            let origen = i.montaje.origen.clone();
            let gc = gtk::GestureClick::builder().button(3).build();
            let w = self.yo.clone();
            gc.connect_pressed(move |_, _, _, _| {
                if let Some(v) = w.upgrade() {
                    v.formatear(Some(origen.clone()));
                }
            });
            b.add_controller(gc);
            b.set_tooltip_text(Some("Clic derecho para formatear"));
        }
        if let Some(i) = info.as_ref().filter(|i| !i.escribible) {
            let motivo = if i.montaje.solo_lectura { "Solo lectura" } else { "Sin permiso de escritura" };
            let e = ui::etiqueta(motivo, "extra");
            e.add_css_class("aviso-escritura");
            e.set_xalign(0.0);
            e.set_ellipsize(gtk::pango::EllipsizeMode::End);
            t.append(&e);
        }
        if let Some((libre, total)) = espacio {
            let usado = 1.0 - libre as f64 / total as f64;
            let barra = gtk::ProgressBar::new();
            barra.add_css_class("uso");
            barra.set_fraction(usado);
            if usado > 0.9 {
                barra.add_css_class("lleno");
            }
            t.append(&barra);
        }
        f.append(&t);
        b.set_child(Some(&f));
        self.enlazar_lugar(&b, ruta.to_path_buf());
        fila.append(&b);
        if let Some(i) = info.filter(|i| matches!(i.arreglo, unidades::Arreglo::Remontar | unidades::Arreglo::HacerMia)) {
            let e = ui::boton("\u{f023}", "Permitir escritura");
            e.add_css_class("mini");
            e.set_valign(gtk::Align::Center);
            let (w, n) = (self.yo.clone(), nombre.to_string());
            e.connect_clicked(move |_| {
                let w = w.clone();
                unidades::permitir_escritura(&i, &n, move || {
                    if let Some(v) = w.upgrade() {
                        v.construir_lateral();
                    }
                });
            });
            fila.append(&e);
        }
        if let Some(m) = montaje
            && (m.can_unmount() || m.can_eject())
        {
            let e = ui::boton("\u{f052}", "Desconectar");
            e.add_css_class("mini");
            e.set_valign(gtk::Align::Center);
            e.connect_clicked(move |_| {
                if m.can_eject() {
                    let n = m.name();
                    m.eject_with_operation(gio::MountUnmountFlags::NONE, gio::MountOperation::NONE, gio::Cancellable::NONE, move |r| match r {
                        Ok(()) => ui::aviso(&format!("«{n}» se puede retirar")),
                        Err(e) => ui::aviso_error(e.message()),
                    });
                } else {
                    red::desmontar(&m);
                }
            });
            fila.append(&e);
        }
        fila.upcast()
    }

    /// Diálogo para formatear una unidad extraíble; al acabar abre la unidad nueva.
    fn formatear(&self, dispositivo: Option<String>) {
        let w = self.yo.clone();
        formatear::dialogo(dispositivo, move |punto| {
            if let Some(v) = w.upgrade() {
                v.construir_lateral();
                if !punto.is_empty() {
                    v.poner_modo("archivos");
                    v.panel().ir(Ubic::Local(PathBuf::from(punto)));
                }
            }
        });
    }

    fn marcar_lugar(&self) {
        let clave = match self.panel().ubic() {
            Ubic::Local(p) => p.to_string_lossy().into_owned(),
            Ubic::Etiqueta(n) => format!("etq:{n}"),
            Ubic::Papelera => "papelera".into(),
            Ubic::Remota(..) => String::new(),
        };
        for (k, b) in self.lugares.borrow().iter() {
            if *k == clave {
                b.add_css_class("actual");
            } else {
                b.remove_css_class("actual");
            }
        }
    }

    // ── Acciones ────────────────────────────────────────────────────

    fn accion(&self, nombre: &str, f: impl Fn(&Ventana) + 'static) {
        let a = gio::SimpleAction::new(nombre, None);
        let w = self.yo.clone();
        a.connect_activate(move |_, _| {
            if let Some(v) = w.upgrade() {
                f(&v);
            }
        });
        self.win.add_action(&a);
    }

    /// Acción solo para la vista de archivos.
    fn accion_archivos(&self, nombre: &str, f: impl Fn(&Ventana) + 'static) {
        let n = nombre.to_string();
        self.accion(nombre, move |v| {
            // Con el foco en un campo de texto, las teclas son para el texto.
            if let Some(t) = v.texto_enfocado() {
                match n.as_str() {
                    "copiar" => drop(t.activate_action("clipboard.copy", None)),
                    "cortar" | "borrar" => drop(t.activate_action("clipboard.cut", None)),
                    "pegar" => drop(t.activate_action("clipboard.paste", None)),
                    "todo" => drop(t.activate_action("selection.select-all", None)),
                    "papelera" => t.emit_by_name::<()>("delete-from-cursor", &[&gtk::DeleteType::Chars, &1i32]),
                    _ if v.puede_actuar() => f(v),
                    _ => {}
                }
                return;
            }
            if v.puede_actuar() {
                f(v);
            }
        });
    }

    /// Las acciones de archivos solo con la vista de archivos delante.
    fn puede_actuar(&self) -> bool {
        self.en_archivos() && !self.vr.abierta() && !ui::hay_modal()
    }

    fn texto_enfocado(&self) -> Option<gtk::Text> {
        let f = gtk::prelude::GtkWindowExt::focus(&self.win)?;
        f.clone().downcast::<gtk::Text>().ok().or_else(|| f.ancestor(gtk::Text::static_type()).and_downcast())
    }

    fn acciones(&self) {
        self.accion_archivos("abrir", |v| v.panel().abrir_seleccion());
        self.accion_archivos("vista-rapida", |v| v.vr.abrir(v.panel()));
        self.accion_archivos("copiar", |v| v.al_portapapeles(false));
        self.accion_archivos("cortar", |v| v.al_portapapeles(true));
        self.accion_archivos("pegar", |v| v.pegar());
        self.accion_archivos("copiar-otro", |v| v.al_otro(Tipo::Copiar));
        self.accion_archivos("mover-otro", |v| v.al_otro(Tipo::Mover));
        self.accion_archivos("renombrar", |v| v.renombrar());
        self.accion_archivos("papelera", |v| v.borrar(false));
        self.accion_archivos("restaurar", |v| v.panel().restaurar_seleccion());
        self.accion_archivos("vaciar-papelera", |v| v.panel().vaciar_papelera());
        self.accion_archivos("ver-papelera", |v| v.panel().ir(Ubic::Papelera));
        self.accion_archivos("borrar", |v| v.borrar(true));
        self.accion_archivos("nueva-carpeta", |v| v.nueva_carpeta(true));
        self.accion_archivos("nuevo-archivo", |v| v.nueva_carpeta(false));
        self.accion_archivos("etiquetas", |v| v.etiquetar());
        self.accion_archivos("copiar-ruta", |v| {
            let r = v.panel().rutas_seleccionadas();
            let t = if r.is_empty() { v.panel().carpeta().unwrap_or_default() } else { r.join("\n") };
            v.win.clipboard().set_text(&t);
            ui::aviso("Ruta copiada");
        });
        self.accion_archivos("ocultos", |v| {
            let on = !v.paneles[0].ocultos.get();
            for p in &v.paneles {
                p.poner_ocultos(on);
            }
            v.marcar_ocultos();
            ui::aviso(if on { "Mostrando archivos ocultos" } else { "Ocultos escondidos" });
        });
        self.accion_archivos("partir", |v| v.partir(!v.dividido.get(), true));
        self.accion_archivos("lista", |v| {
            for p in &v.paneles {
                p.poner_rejilla(false);
            }
        });
        self.accion_archivos("rejilla", |v| {
            for p in &v.paneles {
                p.poner_rejilla(true);
            }
        });
        self.accion_archivos("favorito", |v| {
            let Ubic::Local(p) = v.panel().ubic() else { return };
            let s = p.to_string_lossy().into_owned();
            let nuevo = {
                let mut e = v.estado.borrow_mut();
                if e.favoritos.contains(&s) {
                    false
                } else {
                    e.favoritos.push(s);
                    true
                }
            };
            if nuevo {
                v.guardar_estado();
                v.construir_lateral();
                ui::aviso("Añadido a favoritos (clic derecho para quitarlo)");
            }
        });
        self.accion_archivos("buscar", |v| v.panel().mostrar_filtro(""));
        self.accion_archivos("ruta", |v| v.panel().editar_ruta());
        self.accion_archivos("recargar", |v| v.panel().recargar());
        self.accion("lateral", |v| v.alternar_lateral());
        self.accion("paleta", |v| v.paleta());
        self.accion("personalizar", |_| personalizar::abrir());
        self.accion("zoom-mas", |v| v.cambiar_zoom(Some(1)));
        self.accion("zoom-menos", |v| v.cambiar_zoom(Some(-1)));
        self.accion("zoom-normal", |v| v.cambiar_zoom(None));
        self.accion_archivos("todo", |v| v.panel().seleccionar_todo());
        self.accion_archivos("igualar", |v| {
            if !v.dividido.get() {
                v.partir(true, true);
            }
            v.otro().ir(v.panel().ubic());
        });
        self.accion_archivos("intercambiar", |v| {
            if !v.dividido.get() {
                return;
            }
            let (a, b) = (v.paneles[0].ubic(), v.paneles[1].ubic());
            v.paneles[0].ir(b);
            v.paneles[1].ir(a);
        });
        self.accion_archivos("terminal", |v| {
            let d = match v.panel().ubic() {
                Ubic::Local(p) => p,
                Ubic::Remota(c, r) => {
                    let destino = format!("{}@{}", c.srv.usuario, c.srv.host);
                    let cmd = format!("cd '{}' && exec $SHELL -l", r.replace('\'', "'\\''"));
                    let puerto = c.srv.puerto.to_string();
                    if archivos::abrir_terminal(None, &["ssh", "-t", "-p", &puerto, &destino, &cmd]).is_none() {
                        ui::aviso_error("No hay ningún terminal instalado");
                    }
                    return;
                }
                Ubic::Etiqueta(_) => archivos::casa(),
                Ubic::Papelera => papelera::de_casa(),
            };
            if archivos::abrir_terminal(Some(&d), &[]).is_none() {
                ui::aviso_error("No hay ningún terminal instalado");
            }
        });
        self.accion_archivos("atras", |v| v.panel().atras());
        self.accion_archivos("adelante", |v| v.panel().adelante());
        self.accion_archivos("subir", |v| v.panel().subir());
        self.accion_archivos("casa", |v| v.panel().ir_local(archivos::casa()));
        self.accion_archivos("comprimir", |v| v.comprimir());
        self.accion_archivos("extraer", |v| v.extraer());
        self.accion_archivos("abrir-otro", |v| {
            let Some(e) = v.panel().seleccionadas().into_iter().find(|e| e.dir) else { return };
            if !v.dividido.get() {
                v.partir(true, true);
            }
            let u = match v.panel().ubic() {
                Ubic::Remota(c, _) => Ubic::Remota(c, e.ruta.clone()),
                _ => Ubic::Local(PathBuf::from(&e.ruta)),
            };
            v.otro().ir(u);
        });
        self.accion_archivos("ejecutable", |v| {
            use std::os::unix::fs::PermissionsExt;
            for e in v.panel().seleccionadas() {
                if e.remota || e.dir {
                    continue;
                }
                // Quita la x a todos o se la pone a quien puede leer.
                let modo = if e.modo & 0o111 != 0 { e.modo & !0o111 } else { e.modo | ((e.modo & 0o444) >> 2) };
                let _ = std::fs::set_permissions(&e.ruta, std::fs::Permissions::from_mode(modo & 0o7777));
            }
            v.panel().recargar();
        });
        self.accion("modo-archivos", |v| v.poner_modo("archivos"));
        self.accion("modo-escaner", |v| v.poner_modo("escaner"));
        self.accion("modo-mqtt", |v| v.poner_modo("mqtt"));
        self.accion("modo-espacio", |v| v.poner_modo("espacio"));
        // Analizar el espacio de la carpeta seleccionada (o de la actual).
        self.accion("analizar-espacio", |v| {
            let p = v.panel();
            if matches!(p.sitio(), Sitio::Remoto(_)) {
                ui::aviso_error("El uso del disco solo analiza carpetas de este equipo");
                return;
            }
            let sel = p.seleccionadas();
            let ruta = match sel.as_slice() {
                [e] if e.dir && !e.remota => Some(PathBuf::from(&e.ruta)),
                _ => match p.ubic() {
                    Ubic::Local(r) => Some(r),
                    _ => None,
                },
            };
            match ruta {
                Some(r) => {
                    v.poner_modo("espacio");
                    if let Some(esp) = v.esp.borrow().as_ref() {
                        espacio::analizar(esp, r);
                    }
                }
                None => ui::aviso_error("Elige una carpeta para analizar su espacio"),
            }
        });
        self.accion("servidor", |v| {
            v.poner_modo("archivos");
            if !v.dividido.get() {
                v.partir(true, true);
                v.panel_enfocado(1);
            }
            servidores::dialogo(None, Rc::downgrade(v.panel()));
        });
        self.accion("formatear", |v| v.formatear(None));
        self.accion("conectar-red", |v| {
            v.poner_modo("archivos");
            red::dialogo(Rc::downgrade(v.panel()));
        });
        self.accion("nueva-ventana", |v| {
            let inicio = match v.panel().ubic() {
                Ubic::Local(p) => Some(p),
                _ => None,
            };
            if let Some(app) = v.win.application() {
                Ventana::nueva(&app, inicio);
            }
        });
        self.accion("cerrar", |v| v.win.close());

        // Abrir con (parámetro: id de la aplicación).
        let a = gio::SimpleAction::new("abrir-con", Some(glib::VariantTy::STRING));
        let w = self.yo.clone();
        a.connect_activate(move |_, p| {
            let (Some(v), Some(id)) = (w.upgrade(), p.and_then(|p| p.str().map(String::from))) else { return };
            let Some(app) = gio::AppInfo::all().into_iter().find(|a| a.id().as_deref() == Some(id.as_str())) else { return };
            let files: Vec<gio::File> = v.panel().seleccionadas().iter().filter(|e| !e.remota).map(|e| gio::File::for_path(&e.ruta)).collect();
            if let Err(e) = app.launch(&files, gio::AppLaunchContext::NONE) {
                ui::aviso_error(e.message());
            }
        });
        self.win.add_action(&a);
    }

    /// Teclas que no son atajos: Espacio, Tab y la vista rápida.
    fn teclas(&self) {
        let k = gtk::EventControllerKey::new();
        k.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = self.yo.clone();
        k.connect_key_pressed(move |_, tecla, _, m| {
            let Some(v) = w.upgrade() else { return glib::Propagation::Proceed };
            let escribiendo = gtk::prelude::GtkWindowExt::focus(&v.win)
                .is_some_and(|f| f.is::<gtk::Text>() || f.is::<gtk::TextView>() || f.ancestor(gtk::Entry::static_type()).is_some());
            if v.vr.abierta() {
                let vertical = matches!(tecla, gdk::Key::Up | gdk::Key::Down);
                match tecla {
                    gdk::Key::space | gdk::Key::Escape => v.vr.cerrar(),
                    gdk::Key::Left | gdk::Key::Up => v.vr.mover(v.panel(), -1, vertical),
                    gdk::Key::Right | gdk::Key::Down => v.vr.mover(v.panel(), 1, vertical),
                    gdk::Key::Return | gdk::Key::KP_Enter => {
                        v.vr.cerrar();
                        v.panel().abrir_seleccion();
                    }
                    _ => return glib::Propagation::Proceed,
                }
                return glib::Propagation::Stop;
            }
            if escribiendo || !v.en_archivos() || ui::hay_modal() {
                return glib::Propagation::Proceed;
            }
            match tecla {
                gdk::Key::space if m.is_empty() => {
                    v.vr.abrir(v.panel());
                    glib::Propagation::Stop
                }
                gdk::Key::Tab | gdk::Key::ISO_Left_Tab if v.dividido.get() && !m.contains(gdk::ModifierType::CONTROL_MASK) => {
                    let i = 1 - v.activo.get();
                    v.panel_enfocado(i);
                    v.paneles[i].enfocar_vista();
                    glib::Propagation::Stop
                }
                gdk::Key::Escape if v.panel().filtro_visible() => {
                    v.panel().cerrar_filtro();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.win.add_controller(k);
    }

    // ── Operaciones ─────────────────────────────────────────────────

    fn al_portapapeles(&self, cortar: bool) {
        let p = self.panel();
        let rutas = p.rutas_seleccionadas();
        if rutas.is_empty() {
            return;
        }
        let n = rutas.len();
        if matches!(p.sitio(), Sitio::Local) {
            let files: Vec<gio::File> = rutas.iter().map(gio::File::for_path).collect();
            let fl = gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value());
            let txt = gdk::ContentProvider::for_value(&rutas.join("\n").to_value());
            let _ = self.win.clipboard().set_content(Some(&gdk::ContentProvider::new_union(&[fl, txt])));
        }
        PORTAPAPELES.with_borrow_mut(|c| *c = Some((p.sitio(), rutas, cortar)));
        ui::aviso(&format!("{} {} elemento{}", if cortar { "Cortado" } else { "Copiado" }, n, if n == 1 { "" } else { "s" }));
    }

    fn pegar(&self) {
        let p = self.panel().clone();
        let Some(dest) = p.carpeta() else { return };
        let destino_sitio = p.sitio();
        if let Some((sitio, rutas, cortar)) = PORTAPAPELES.with_borrow(|c| c.clone()) {
            if cortar {
                PORTAPAPELES.with_borrow_mut(|c| *c = None);
            }
            let p2 = p.clone();
            trabajos::lanzar(if cortar { Tipo::Mover } else { Tipo::Copiar }, sitio, rutas, destino_sitio, dest, move || p2.recargar());
            return;
        }
        // Del portapapeles del sistema (archivos copiados en otra aplicación).
        let cb = self.win.clipboard();
        glib::spawn_future_local(async move {
            if let Ok(v) = cb.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await
                && let Ok(fl) = v.get::<gdk::FileList>()
            {
                let rutas: Vec<String> = fl.files().iter().filter_map(|f| f.path()).map(|p| p.to_string_lossy().into_owned()).collect();
                let p2 = p.clone();
                trabajos::lanzar(Tipo::Copiar, Sitio::Local, rutas, destino_sitio, dest, move || p2.recargar());
            }
        });
    }

    fn al_otro(&self, tipo: Tipo) {
        if !self.dividido.get() {
            ui::aviso("Abre la pantalla partida (F3) para copiar o mover al otro lado");
            self.partir(true, true);
            return;
        }
        let (p, o) = (self.panel().clone(), self.otro().clone());
        let rutas = p.rutas_seleccionadas();
        let Some(dest) = o.carpeta() else {
            ui::aviso_error("El otro panel no está en una carpeta");
            return;
        };
        let (p2, o2) = (p.clone(), o.clone());
        trabajos::lanzar(tipo, p.sitio(), rutas, o.sitio(), dest, move || {
            o2.recargar();
            if tipo == Tipo::Mover {
                p2.recargar();
            }
        });
    }

    fn renombrar(&self) {
        let p = self.panel().clone();
        if matches!(p.ubic(), Ubic::Papelera) {
            ui::aviso("Restaura el elemento para renombrarlo");
            return;
        }
        let sel = p.seleccionadas();
        if sel.len() > 1 {
            if sel.iter().any(|e| e.remota) {
                ui::aviso("El renombrado por lotes solo funciona en carpetas locales");
                return;
            }
            renombrar_lote(sel, p);
            return;
        }
        let Some(e) = sel.into_iter().next() else { return };
        let (base, _) = archivos::partir_extension(&e.nombre);
        let n = if e.dir { -1 } else { base.chars().count() as i32 };
        let inicial = e.nombre.clone();
        ui::pedir_texto("Renombrar", "", &inicial, Some(n), "Renombrar", move |nuevo| {
            if nuevo == e.nombre || nuevo.contains('/') {
                return;
            }
            let padre = remoto::padre(&e.ruta).unwrap_or("/".into());
            let destino = remoto::unir(&padre, &nuevo);
            let p2 = p.clone();
            match p.ubic() {
                Ubic::Remota(c, _) => {
                    let (de, a) = (e.ruta.clone(), destino.clone());
                    glib::spawn_future_local(async move {
                        match remoto::en_rt(async move { c.renombrar(&de, &a).await }).await {
                            Ok(()) => p2.recargar(),
                            Err(err) => ui::aviso_error(&err),
                        }
                    });
                }
                _ => {
                    if Path::new(&destino).exists() {
                        ui::aviso_error(&format!("Ya existe «{nuevo}»"));
                        return;
                    }
                    match std::fs::rename(&e.ruta, &destino) {
                        Ok(()) => {
                            etiquetas::mover_ruta(&e.ruta, &destino);
                            p2.recargar();
                        }
                        Err(err) => ui::aviso_error(&err.to_string()),
                    }
                }
            }
        });
    }

    fn borrar(&self, definitivo: bool) {
        let p = self.panel().clone();
        let sel = p.seleccionadas();
        if sel.is_empty() {
            return;
        }
        let remoto_ = matches!(p.sitio(), Sitio::Remoto(_));
        let que = if sel.len() == 1 { format!("«{}»", sel[0].nombre) } else { format!("{} elementos", sel.len()) };
        // Dentro de la papelera, borrar es para siempre (como en Nautilus).
        if matches!(p.ubic(), Ubic::Papelera) {
            let rutas: Vec<String> = sel.iter().map(|e| e.ruta.clone()).collect();
            ui::confirmar(&format!("¿Borrar {que} para siempre?"), "Se quitará de la papelera. No se puede deshacer.", "Borrar", move || {
                let (p2, rutas) = (p.clone(), rutas.clone());
                glib::spawn_future_local(async move {
                    let r = gio::spawn_blocking(move || rutas.iter().try_for_each(|r| papelera::borrar(Path::new(r)))).await.unwrap_or(Err("Error".into()));
                    if let Err(e) = r {
                        ui::aviso_error(&e);
                    }
                    p2.recargar();
                });
            });
            return;
        }
        if !definitivo && !remoto_ {
            let rutas: Vec<String> = sel.iter().map(|e| e.ruta.clone()).collect();
            self.a_la_papelera(&rutas);
            return;
        }
        let sub = if remoto_ { "Se borrará en el servidor. No se puede deshacer." } else { "No pasa por la papelera. No se puede deshacer." };
        ui::confirmar(&format!("¿Borrar {que}?"), sub, "Borrar", move || {
            let p2 = p.clone();
            let rutas: Vec<String> = sel.iter().map(|e| e.ruta.clone()).collect();
            match p.ubic() {
                Ubic::Remota(c, _) => {
                    glib::spawn_future_local(async move {
                        let r = remoto::en_rt(async move {
                            for r in rutas {
                                c.borrar(&r).await?;
                            }
                            Ok::<(), String>(())
                        })
                        .await;
                        if let Err(e) = r {
                            ui::aviso_error(&e);
                        }
                        p2.recargar();
                    });
                }
                _ => {
                    glib::spawn_future_local(async move {
                        let r = gio::spawn_blocking(move || {
                            for r in &rutas {
                                archivos::borrar_local(Path::new(r))?;
                            }
                            Ok::<(), String>(())
                        })
                        .await
                        .unwrap_or(Err("Error".into()));
                        if let Err(e) = r {
                            ui::aviso_error(&e);
                        }
                        p2.recargar();
                    });
                }
            }
        });
    }

    fn nueva_carpeta(&self, carpeta: bool) {
        let p = self.panel().clone();
        let Some(dir) = p.carpeta() else { return };
        let inicial = if carpeta { "Carpeta nueva" } else { "Documento nuevo.txt" };
        let sel = if carpeta { None } else { Some(15) };
        ui::pedir_texto(if carpeta { "Nueva carpeta" } else { "Nuevo archivo" }, "", inicial, sel, "Crear", move |n| {
            let ruta = remoto::unir(&dir, &n);
            let p2 = p.clone();
            match p.ubic() {
                Ubic::Remota(c, _) => {
                    let r2 = ruta.clone();
                    glib::spawn_future_local(async move {
                        let r = remoto::en_rt(async move {
                            if carpeta {
                                c.crear_carpeta(&r2).await
                            } else {
                                c.sftp.create(r2.as_str()).await.map(|_| ()).map_err(|e| e.to_string())
                            }
                        })
                        .await;
                        match r {
                            Ok(()) => p2.recargar(),
                            Err(e) => ui::aviso_error(&e),
                        }
                    });
                }
                _ => {
                    let r = if carpeta {
                        std::fs::create_dir(&ruta)
                    } else {
                        std::fs::OpenOptions::new().write(true).create_new(true).open(&ruta).map(|_| ())
                    };
                    match r {
                        Ok(()) => p2.recargar(),
                        Err(e) => ui::aviso_error(&e.to_string()),
                    }
                }
            }
        });
    }

    fn etiquetar(&self) {
        let p = self.panel();
        if matches!(p.sitio(), Sitio::Remoto(_)) {
            ui::aviso("Las etiquetas son para archivos de este equipo");
            return;
        }
        let mut rutas = p.rutas_seleccionadas();
        if rutas.is_empty()
            && let Some(c) = p.carpeta()
        {
            rutas.push(c);
        }
        let pop = etiquetas::popover(rutas);
        let (w, x, y) = match self.ancla.borrow_mut().take() {
            Some(a) => a,
            None => (p.raiz.clone().upcast(), p.raiz.width() as f64 / 2.0, 60.0),
        };
        pop.set_parent(&w);
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    fn comprimir(&self) {
        let p = self.panel().clone();
        let sel = p.seleccionadas();
        let Some(dir) = p.carpeta() else { return };
        if sel.is_empty() || sel.iter().any(|e| e.remota) {
            return;
        }
        let base = if sel.len() == 1 { archivos::partir_extension(&sel[0].nombre).0 } else { "Archivo".into() };
        let m = ui::modal("Comprimir", &format!("{} elementos", sel.len()));
        let nombre = gtk::Entry::new();
        nombre.set_text(&base);
        m.cuerpo.append(&ui::campo("NOMBRE", &nombre));
        let fila = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        const FORMATOS: [(&str, &str, &str, &str, &str); 3] =
            [("zip", "\u{f410}", "#89b4fa", "ZIP", "Para cualquiera"), ("tar.gz", "\u{f187}", "#a6e3a1", "TAR.GZ", "Unix de siempre"), ("7z", "\u{f1c6}", "#cba6f7", "7Z", "Lo más pequeño")];
        let elegido = Rc::new(Cell::new(0usize));
        let mut ts = Vec::new();
        for (i, (_, g, c, n, d)) in FORMATOS.iter().enumerate() {
            let t = ui::tarjeta(g, c, n, d);
            t.set_hexpand(true);
            if i == 0 {
                t.add_css_class("elegida");
            }
            fila.append(&t);
            ts.push(t);
        }
        for (i, t) in ts.iter().enumerate() {
            let (el, ts2) = (elegido.clone(), ts.clone());
            t.connect_clicked(move |_| {
                el.set(i);
                for (j, x) in ts2.iter().enumerate() {
                    if i == j {
                        x.add_css_class("elegida")
                    } else {
                        x.remove_css_class("elegida")
                    }
                }
            });
        }
        m.cuerpo.append(&fila);
        m.boton_cerrar("Cancelar");
        let ok = m.boton_principal("Comprimir");
        let mw = Rc::downgrade(&m);
        ok.connect_clicked(move |_| {
            if let Some(m) = mw.upgrade() {
                m.cerrar();
            }
            let ext = FORMATOS[elegido.get()].0;
            let destino = archivos::nombre_libre(Path::new(&dir), &format!("{}.{ext}", nombre.text().trim()));
            let nombres: Vec<String> = sel.iter().map(|e| e.nombre.clone()).collect();
            let (dir2, p2) = (dir.clone(), p.clone());
            ui::aviso("Comprimiendo…");
            glib::spawn_future_local(async move {
                let d3 = destino.clone();
                let r = gio::spawn_blocking(move || {
                    let mut c = if ext == "tar.gz" {
                        let mut c = std::process::Command::new("tar");
                        c.arg("czf").arg(&d3).arg("--");
                        c
                    } else {
                        let mut c = std::process::Command::new("7z");
                        c.arg("a").arg("-y").arg(&d3).arg("--");
                        c
                    };
                    c.args(&nombres).current_dir(&dir2).output().map(|o| o.status.success()).unwrap_or(false)
                })
                .await
                .unwrap_or(false);
                if r {
                    ui::aviso(&format!("Creado «{}»", destino.file_name().unwrap_or_default().to_string_lossy()));
                } else {
                    ui::aviso_error("No se pudo comprimir (¿falta 7z?)");
                }
                p2.recargar();
            });
        });
    }

    fn extraer(&self) {
        let p = self.panel().clone();
        let Some(dir) = p.carpeta() else { return };
        for e in p.seleccionadas() {
            if e.remota || e.dir {
                continue;
            }
            let (base, _) = archivos::partir_extension(&e.nombre);
            let destino = archivos::nombre_libre(Path::new(&dir), &base);
            let p2 = p.clone();
            let n = e.nombre.clone();
            ui::aviso(&format!("Extrayendo «{n}»…"));
            glib::spawn_future_local(async move {
                let (ruta, d2) = (e.ruta.clone(), destino.clone());
                let ok = gio::spawn_blocking(move || {
                    let _ = std::fs::create_dir_all(&d2);
                    let l = ruta.to_lowercase();
                    let tar = [".tar", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2", ".tar.zst"].iter().any(|s| l.ends_with(s));
                    let o = if tar {
                        std::process::Command::new("tar").arg("xf").arg(&ruta).arg("-C").arg(&d2).output()
                    } else {
                        std::process::Command::new("7z").arg("x").arg("-y").arg(format!("-o{}", d2.display())).arg(&ruta).output()
                    };
                    o.map(|o| o.status.success()).unwrap_or(false)
                })
                .await
                .unwrap_or(false);
                if ok {
                    ui::aviso(&format!("Extraído en «{}»", destino.file_name().unwrap_or_default().to_string_lossy()));
                } else {
                    ui::aviso_error(&format!("No se pudo extraer «{n}»"));
                }
                p2.recargar();
            });
        }
    }

    /// Paleta de órdenes: escribe y ejecuta (Ctrl+K).
    fn paleta(&self) {
        let m = ui::modal("Paleta de órdenes", "");
        m.ancho(620);
        let e = gtk::SearchEntry::new();
        e.set_placeholder_text(Some("¿Qué quieres hacer? Escribe una orden o una ruta…"));
        let lista = gtk::ListBox::new();
        lista.add_css_class("paleta");
        lista.set_selection_mode(gtk::SelectionMode::Single);
        let sw = gtk::ScrolledWindow::new();
        sw.set_min_content_height(340);
        sw.set_child(Some(&lista));
        m.cuerpo.append(&e);
        m.cuerpo.append(&sw);
        let mut ordenes: Vec<(String, String, String)> = [
            ("Pantalla partida", "F3", "partir"),
            ("Personalizar la apariencia…", "Ctrl+,", "personalizar"),
            ("Copiar al otro panel", "F5", "copiar-otro"),
            ("Mover al otro panel", "F6", "mover-otro"),
            ("Nueva carpeta", "Ctrl+Mayús+N", "nueva-carpeta"),
            ("Nuevo archivo", "", "nuevo-archivo"),
            ("Renombrar", "F2", "renombrar"),
            ("Etiquetas…", "Ctrl+T", "etiquetas"),
            ("Mostrar u ocultar archivos ocultos", "Ctrl+H", "ocultos"),
            ("Vista de lista", "Ctrl+1", "lista"),
            ("Vista de rejilla", "Ctrl+2", "rejilla"),
            ("Abrir terminal aquí", "F4", "terminal"),
            ("Misma carpeta en el otro panel", "Ctrl+=", "igualar"),
            ("Intercambiar paneles", "Ctrl+U", "intercambiar"),
            ("Añadir a favoritos", "Ctrl+D", "favorito"),
            ("Comprimir…", "", "comprimir"),
            ("Extraer aquí", "", "extraer"),
            ("Copiar la ruta", "Ctrl+Mayús+C", "copiar-ruta"),
            ("Nuevo servidor SFTP…", "Ctrl+Mayús+S", "servidor"),
            ("Conectar unidad de red…", "Ctrl+Mayús+M", "conectar-red"),
            ("Formatear unidad…", "", "formatear"),
            ("Escáner de red", "Ctrl+Alt+2", "modo-escaner"),
            ("MQTT", "Ctrl+Alt+3", "modo-mqtt"),
            ("Uso del disco", "Ctrl+Alt+4", "modo-espacio"),
            ("Analizar el espacio de esta carpeta", "", "analizar-espacio"),
            ("Archivos", "Ctrl+Alt+1", "modo-archivos"),
            ("Barra lateral", "F9", "lateral"),
            ("Nueva ventana", "Ctrl+N", "nueva-ventana"),
            ("Filtrar o buscar en subcarpetas", "Ctrl+F", "buscar"),
            ("Ir a la papelera", "", "ver-papelera"),
            ("Vaciar papelera…", "", "vaciar-papelera"),
        ]
        .iter()
        .map(|(a, b, c)| (a.to_string(), b.to_string(), format!("win.{c}")))
        .collect();
        for f in &self.estado.borrow().favoritos {
            ordenes.push((format!("Ir a {}", archivos::bonita(f)), "\u{f005}".into(), format!("ir:{f}")));
        }
        for s in remoto::cargar_servidores() {
            ordenes.push((format!("Conectar a {}", s.titulo()), "SFTP".into(), format!("srv:{}", s.clave_llavero())));
        }
        for et in etiquetas::todas() {
            ordenes.push((format!("Etiqueta {}", et.nombre), "\u{f02b}".into(), format!("etq:{}", et.nombre)));
        }
        let ordenes = Rc::new(ordenes);
        for (t, a, _) in ordenes.iter() {
            let r = gtk::ListBoxRow::new();
            let f = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let l = ui::etiqueta(t, "");
            l.set_xalign(0.0);
            l.set_hexpand(true);
            f.append(&l);
            f.append(&ui::etiqueta(a, "atajo nf"));
            r.set_child(Some(&f));
            lista.append(&r);
        }
        lista.set_filter_func({
            let (e, ord) = (e.clone(), ordenes.clone());
            move |r| {
                let t = panel::normalizar(&e.text());
                let i = r.index() as usize;
                t.is_empty() || ord.get(i).is_some_and(|(n, _, _)| difuso(&panel::normalizar(n), &t))
            }
        });
        let ejecutar = {
            let (w, mw, ord, e) = (self.yo.clone(), Rc::downgrade(&m), ordenes.clone(), e.clone());
            Rc::new(move |r: Option<gtk::ListBoxRow>| {
                let Some(v) = w.upgrade() else { return };
                let accion = r.filter(|r| r.is_child_visible()).and_then(|r| ord.get(r.index() as usize).map(|(_, _, a)| a.clone()));
                if let Some(m) = mw.upgrade() {
                    m.cerrar();
                }
                let Some(a) = accion else {
                    // Ninguna orden: si parece una ruta, ir allí.
                    let t = e.text().to_string();
                    if t.starts_with('/') || t.starts_with('~') || t.contains("://") {
                        v.poner_modo("archivos");
                        v.panel().ir_a_texto(&t);
                    }
                    return;
                };
                if let Some(r) = a.strip_prefix("ir:") {
                    v.poner_modo("archivos");
                    v.panel().ir_local(r);
                } else if let Some(k) = a.strip_prefix("srv:") {
                    if let Some(s) = remoto::cargar_servidores().into_iter().find(|s| s.clave_llavero() == k) {
                        v.poner_modo("archivos");
                        if !v.dividido.get() {
                            v.partir(true, true);
                            v.panel_enfocado(1);
                        }
                        servidores::conectar(s, v.panel());
                    }
                } else if let Some(n) = a.strip_prefix("etq:") {
                    v.poner_modo("archivos");
                    v.panel().ir(Ubic::Etiqueta(n.to_string()));
                } else if let Some(n) = a.strip_prefix("win.") {
                    let n = n.to_string();
                    let w2 = v.yo.clone();
                    glib::timeout_add_local_once(Duration::from_millis(240), move || {
                        if let Some(v) = w2.upgrade() {
                            ActionGroupExt::activate_action(&v.win, &n, None);
                        }
                    });
                }
            })
        };
        {
            let (l2, sw2) = (lista.clone(), sw.clone());
            e.connect_search_changed(move |_| {
                l2.invalidate_filter();
                // Seleccionar la primera visible.
                let mut i = 0;
                while let Some(r) = l2.row_at_index(i) {
                    if r.is_child_visible() {
                        l2.select_row(Some(&r));
                        break;
                    }
                    i += 1;
                }
                sw2.vadjustment().set_value(0.0);
            });
        }
        {
            let (l2, ej) = (lista.clone(), ejecutar.clone());
            e.connect_activate(move |_| ej(l2.selected_row()));
        }
        {
            let ej = ejecutar.clone();
            lista.connect_row_activated(move |_, r| ej(Some(r.clone())));
        }
        let k = gtk::EventControllerKey::new();
        let l2 = lista.clone();
        k.connect_key_pressed(move |_, t, _, _| {
            let paso = match t {
                gdk::Key::Down => 1,
                gdk::Key::Up => -1,
                _ => return glib::Propagation::Proceed,
            };
            let mut i = l2.selected_row().map(|r| r.index()).unwrap_or(-1);
            loop {
                i += paso;
                let Some(r) = l2.row_at_index(i) else { break };
                if r.is_child_visible() {
                    l2.select_row(Some(&r));
                    break;
                }
            }
            glib::Propagation::Stop
        });
        e.add_controller(k);
        if let Some(r) = lista.row_at_index(0) {
            lista.select_row(Some(&r));
        }
        glib::timeout_add_local_once(Duration::from_millis(60), move || {
            e.grab_focus();
        });
    }

    fn actualizar_titulo(&self) {
        let t = match self.panel().ubic() {
            Ubic::Local(p) => archivos::bonita(&p.to_string_lossy()),
            Ubic::Remota(c, r) => format!("{}:{}", c.srv.titulo(), r),
            Ubic::Etiqueta(n) => format!("Etiqueta {n}"),
            Ubic::Papelera => "Papelera".into(),
        };
        self.win.set_title(Some(&format!("{t} — Teseo")));
    }
}

/// Coincidencia difusa: las letras de `aguja` aparecen en orden.
fn difuso(texto: &str, aguja: &str) -> bool {
    if texto.contains(aguja) {
        return true;
    }
    let mut it = texto.chars();
    aguja.chars().filter(|c| !c.is_whitespace()).all(|c| it.any(|x| x == c))
}

fn renombrar_lote(sel: Vec<archivos::Entrada>, p: Rc<Panel>) {
    let m = ui::modal("Renombrar en lote", &format!("{} elementos. Usa {{n}} para numerar y {{nombre}} para el nombre original.", sel.len()));
    m.ancho(620);
    let buscar = gtk::Entry::new();
    buscar.set_placeholder_text(Some("texto a cambiar"));
    let cambiar = gtk::Entry::new();
    cambiar.set_placeholder_text(Some("por…"));
    let plantilla = gtk::Entry::new();
    plantilla.set_text("{nombre}");
    let inicio = gtk::SpinButton::with_range(0.0, 99999.0, 1.0);
    inicio.set_value(1.0);
    let f1 = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    f1.append(&ui::campo("BUSCAR", &buscar));
    f1.append(&ui::campo("CAMBIAR POR", &cambiar));
    let f2 = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    f2.append(&ui::campo("PLANTILLA", &plantilla));
    let ci = ui::campo("EMPEZAR EN", &inicio);
    ci.set_hexpand(false);
    f2.append(&ci);
    m.cuerpo.append(&f1);
    m.cuerpo.append(&f2);
    let vista = gtk::Label::new(None);
    vista.add_css_class("vr-codigo");
    vista.set_xalign(0.0);
    vista.set_margin_start(10);
    let marco = gtk::Box::new(gtk::Orientation::Vertical, 0);
    marco.add_css_class("vr-codigo-marco");
    let sw = gtk::ScrolledWindow::new();
    sw.set_min_content_height(200);
    sw.set_child(Some(&vista));
    marco.append(&sw);
    m.cuerpo.append(&marco);
    let sel = Rc::new(sel);
    let calcular = {
        let (sel, b, c, pl, ini) = (sel.clone(), buscar.clone(), cambiar.clone(), plantilla.clone(), inicio.clone());
        Rc::new(move || -> Vec<(String, String)> {
            let ancho = (sel.len() + ini.value() as usize).to_string().len();
            sel.iter()
                .enumerate()
                .map(|(i, e)| {
                    let (base, ext) = if e.dir { (e.nombre.clone(), String::new()) } else { archivos::partir_extension(&e.nombre) };
                    let mut n = pl.text().to_string().replace("{nombre}", &base).replace("{n}", &format!("{:0ancho$}", i + ini.value() as usize));
                    if !b.text().is_empty() {
                        n = n.replace(b.text().as_str(), c.text().as_str());
                    }
                    if !ext.is_empty() {
                        n = format!("{n}.{ext}");
                    }
                    (e.ruta.clone(), n)
                })
                .collect()
        })
    };
    let refrescar = {
        let (c, v, sel) = (calcular.clone(), vista.clone(), sel.clone());
        Rc::new(move || {
            let t: Vec<String> = c().iter().zip(sel.iter()).map(|((_, n), e)| format!("{}  →  {}", e.nombre, n)).collect();
            v.set_text(&t.join("\n"));
        })
    };
    for e in [&buscar, &cambiar, &plantilla] {
        let r = refrescar.clone();
        e.connect_changed(move |_| r());
    }
    let r = refrescar.clone();
    inicio.connect_value_changed(move |_| r());
    refrescar();
    m.boton_cerrar("Cancelar");
    let ok = m.boton_principal("Renombrar todo");
    let mw = Rc::downgrade(&m);
    ok.connect_clicked(move |_| {
        let cambios = calcular();
        let mut fallos = 0;
        for (de, nuevo) in cambios {
            let padre = Path::new(&de).parent().map(Path::to_path_buf).unwrap_or_default();
            let a = padre.join(&nuevo);
            if a.to_string_lossy() == de {
                continue;
            }
            if a.exists() || std::fs::rename(&de, &a).is_err() {
                fallos += 1;
            } else {
                etiquetas::mover_ruta(&de, &a.to_string_lossy());
            }
        }
        if fallos > 0 {
            ui::aviso_error(&format!("{fallos} no se pudieron renombrar (ya existían)"));
        }
        if let Some(m) = mw.upgrade() {
            m.cerrar();
        }
        p.recargar();
    });
}

impl Anfitrion for Ventana {
    fn panel_enfocado(&self, i: usize) {
        self.activo.set(i);
        for (j, p) in self.paneles.iter().enumerate() {
            p.marcar_activo(j == i && self.dividido.get());
        }
        self.marcar_lugar();
        self.actualizar_titulo();
    }

    fn menu_contextual(&self, i: usize, w: &gtk::Widget, x: f64, y: f64, sobre: bool) {
        self.panel_enfocado(i);
        *self.ancla.borrow_mut() = Some((w.clone(), x, y));
        let p = self.panel();
        let sel = p.seleccionadas();
        let menu = gio::Menu::new();
        let remoto_ = matches!(p.sitio(), Sitio::Remoto(_));
        let sec = |items: &[(&str, &str)]| {
            let s = gio::Menu::new();
            for (t, a) in items {
                s.append(Some(t), Some(a));
            }
            s
        };
        if matches!(p.ubic(), Ubic::Papelera) {
            if sobre && !sel.is_empty() {
                menu.append_section(None, &sec(&[("Restaurar", "win.restaurar")]));
                menu.append_section(None, &sec(&[("Abrir", "win.abrir"), ("Vista rápida", "win.vista-rapida"), ("Copiar", "win.copiar")]));
                menu.append_section(None, &sec(&[("Borrar para siempre…", "win.borrar")]));
            }
            menu.append_section(None, &sec(&[("Vaciar papelera…", "win.vaciar-papelera")]));
            menu.append_section(None, &sec(&[("Seleccionar todo", "win.todo"), ("Recargar", "win.recargar")]));
        } else if sobre && !sel.is_empty() {
            let s1 = sec(&[("Abrir", "win.abrir"), ("Vista rápida", "win.vista-rapida")]);
            if sel.len() == 1 && sel[0].dir {
                s1.append(Some("Abrir en el otro panel"), Some("win.abrir-otro"));
                if !remoto_ {
                    s1.append(Some("Analizar espacio"), Some("win.analizar-espacio"));
                }
            }
            if !remoto_ && !sel[0].dir {
                let ct = gio::content_type_from_mime_type(&sel[0].tipo()).unwrap_or_else(|| sel[0].tipo().into());
                let apps = gio::AppInfo::recommended_for_type(&ct);
                if !apps.is_empty() {
                    let sub = gio::Menu::new();
                    for a in apps.iter().take(10) {
                        if let Some(id) = a.id() {
                            let it = gio::MenuItem::new(Some(&a.display_name()), None);
                            it.set_action_and_target_value(Some("win.abrir-con"), Some(&id.to_variant()));
                            sub.append_item(&it);
                        }
                    }
                    s1.append_submenu(Some("Abrir con"), &sub);
                }
            }
            menu.append_section(None, &s1);
            let mut s2 = vec![("Cortar", "win.cortar"), ("Copiar", "win.copiar")];
            if self.dividido.get() {
                s2.push(("Copiar al otro panel", "win.copiar-otro"));
                s2.push(("Mover al otro panel", "win.mover-otro"));
            }
            s2.push(("Copiar la ruta", "win.copiar-ruta"));
            menu.append_section(None, &sec(&s2));
            let mut s3 = vec![("Renombrar…", "win.renombrar")];
            if !remoto_ {
                s3.push(("Etiquetas…", "win.etiquetas"));
                s3.push(("Comprimir…", "win.comprimir"));
                if sel.iter().any(|e| {
                    let n = e.nombre.to_lowercase();
                    [".zip", ".tar", ".gz", ".tgz", ".xz", ".bz2", ".7z", ".rar", ".zst"].iter().any(|s| n.ends_with(s))
                }) {
                    s3.push(("Extraer aquí", "win.extraer"));
                }
                if sel.iter().all(|e| !e.dir) {
                    s3.push((if sel[0].ejecutable() { "Quitar permiso de ejecución" } else { "Hacer ejecutable" }, "win.ejecutable"));
                }
            }
            menu.append_section(None, &sec(&s3));
            if remoto_ {
                menu.append_section(None, &sec(&[("Borrar del servidor…", "win.borrar")]));
            } else {
                menu.append_section(None, &sec(&[("Mover a la papelera", "win.papelera"), ("Borrar definitivamente…", "win.borrar")]));
            }
        } else {
            menu.append_section(None, &sec(&[("Nueva carpeta", "win.nueva-carpeta"), ("Nuevo archivo", "win.nuevo-archivo"), ("Pegar", "win.pegar")]));
            let mut s = vec![("Abrir terminal aquí", "win.terminal"), ("Copiar la ruta", "win.copiar-ruta")];
            if !remoto_ {
                s.push(("Etiquetas de la carpeta…", "win.etiquetas"));
                s.push(("Añadir a favoritos", "win.favorito"));
                if matches!(p.ubic(), Ubic::Local(_)) {
                    s.push(("Analizar espacio", "win.analizar-espacio"));
                }
            }
            menu.append_section(None, &sec(&s));
            menu.append_section(None, &sec(&[("Seleccionar todo", "win.todo"), ("Mostrar ocultos", "win.ocultos"), ("Recargar", "win.recargar")]));
        }
        let pm = gtk::PopoverMenu::from_model(Some(&menu));
        pm.set_has_arrow(false);
        pm.set_parent(w);
        pm.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pm.set_halign(gtk::Align::Start);
        pm.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pm.popup();
    }

    fn ubicacion_cambiada(&self, i: usize) {
        if i == self.activo.get() {
            self.marcar_lugar();
            self.actualizar_titulo();
        }
    }

    fn soltar(&self, i: usize, origen: Sitio, rutas: Vec<String>, mover: bool) {
        let p = self.paneles[i].clone();
        if matches!(p.ubic(), Ubic::Papelera) {
            if matches!(origen, Sitio::Local) {
                self.a_la_papelera(&rutas);
            }
            return;
        }
        let Some(dest) = p.carpeta() else { return };
        // Soltar en la misma carpeta de la que salió: nada.
        if matches!((&origen, p.sitio()), (Sitio::Local, Sitio::Local)) && rutas.iter().all(|r| remoto::padre(r).as_deref() == Some(dest.as_str())) {
            return;
        }
        let o = self.paneles[1 - i].clone();
        trabajos::lanzar(if mover { Tipo::Mover } else { Tipo::Copiar }, origen, rutas, p.sitio(), dest, move || {
            p.recargar();
            if mover {
                o.recargar();
            }
        });
    }
}
