//! Piezas de interfaz comunes: avisos flotantes, diálogos de cristal sobre
//! la propia ventana (con animación de entrada) y pequeños ayudantes.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, glib};

thread_local! {
    /// Capa superpuesta de la ventana activa (diálogos y avisos).
    static CAPA: RefCell<Option<gtk::Overlay>> = const { RefCell::new(None) };
    static AVISOS: RefCell<Option<gtk::Box>> = const { RefCell::new(None) };
    static MODALES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// ¿Hay algún diálogo de cristal abierto?
pub fn hay_modal() -> bool {
    MODALES.with(|m| m.get() > 0)
}

pub fn registrar_capa(o: &gtk::Overlay, avisos: &gtk::Box) {
    CAPA.with_borrow_mut(|c| *c = Some(o.clone()));
    AVISOS.with_borrow_mut(|c| *c = Some(avisos.clone()));
}

pub fn etiqueta(t: &str, clase: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(t));
    if !clase.is_empty() {
        for c in clase.split(' ') {
            l.add_css_class(c);
        }
    }
    l
}

/// Icono de la fuente Nerd.
pub fn nf(glifo: &str) -> gtk::Label {
    etiqueta(glifo, "nf")
}

pub fn boton(glifo: &str, ayuda: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("boton");
    b.set_child(Some(&nf(glifo)));
    if !ayuda.is_empty() {
        b.set_tooltip_text(Some(ayuda));
    }
    b.set_focus_on_click(false);
    b
}

pub fn boton_texto(t: &str, clase: &str) -> gtk::Button {
    let b = gtk::Button::with_label(t);
    for c in clase.split(' ') {
        b.add_css_class(c);
    }
    b
}

/// Botón de la barra lateral: icono de color, nombre y, si hay, una línea pequeña debajo.
pub fn boton_lugar(glifo: &str, color: &str, nombre: &str, extra: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("lugar");
    let f = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let i = etiqueta("", "icono");
    i.set_markup(&format!("<span foreground='{color}'>{glifo}</span>"));
    f.append(&i);
    let t = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let n = etiqueta(nombre, "nombre");
    n.set_xalign(0.0);
    n.set_ellipsize(gtk::pango::EllipsizeMode::End);
    t.append(&n);
    if !extra.is_empty() {
        let e = etiqueta(extra, "extra");
        e.set_xalign(0.0);
        e.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        t.append(&e);
    }
    f.append(&t);
    b.set_child(Some(&f));
    b
}

/// Aplica una clase y la quita en el siguiente fotograma: así la
/// transición CSS anima la entrada del widget.
pub fn animar_entrada(w: &impl IsA<gtk::Widget>, clase: &str) {
    let w = w.clone().upcast::<gtk::Widget>();
    w.add_css_class(clase);
    let clase = clase.to_string();
    glib::timeout_add_local_once(Duration::from_millis(16), move || {
        w.remove_css_class(&clase);
    });
}

// ── Avisos ──────────────────────────────────────────────────────────

fn aviso_con(t: &str, error: bool) {
    let Some(caja) = AVISOS.with_borrow(|a| a.clone()) else {
        eprintln!("teseo: {t}");
        return;
    };
    let rev = gtk::Revealer::new();
    rev.set_transition_type(gtk::RevealerTransitionType::SlideUp);
    rev.set_transition_duration(260);
    let tarjeta = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    tarjeta.add_css_class("vidrio");
    tarjeta.add_css_class("aviso");
    if error {
        tarjeta.add_css_class("error");
    }
    let i = nf(if error { "\u{f071}" } else { "\u{f05a}" });
    if error {
        i.set_markup("<span foreground='#f38ba8'>\u{f071}</span>");
    } else {
        i.set_markup("<span foreground='#cba6f7'>\u{f05a}</span>");
    }
    tarjeta.append(&i);
    let l = etiqueta(t, "");
    l.set_wrap(true);
    l.set_max_width_chars(70);
    tarjeta.append(&l);
    rev.set_child(Some(&tarjeta));
    caja.append(&rev);
    rev.set_reveal_child(true);
    let dura = if error { 5200 } else { 2600 };
    glib::timeout_add_local_once(Duration::from_millis(dura), move || {
        rev.set_reveal_child(false);
        let caja = caja.clone();
        let r2 = rev.clone();
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if r2.parent().is_some() {
                caja.remove(&r2);
            }
        });
    });
}

pub fn aviso(t: &str) {
    aviso_con(t, false);
}

pub fn aviso_error(t: &str) {
    aviso_con(t, true);
}

// ── Diálogos de cristal dentro de la ventana ─────────────────────────

pub struct Modal {
    fondo: gtk::Box,
    tarjeta: gtk::Box,
    pub cuerpo: gtk::Box,
    pub botones: gtk::Box,
    al_cerrar: RefCell<Vec<Box<dyn Fn()>>>,
    cerrado: std::cell::Cell<bool>,
    bloqueado: std::cell::Cell<bool>,
}

impl Modal {
    pub fn cerrar(&self) {
        if self.cerrado.replace(true) {
            return;
        }
        MODALES.with(|m| m.set(m.get().saturating_sub(1)));
        self.tarjeta.remove_css_class("visible");
        self.fondo.remove_css_class("visible");
        let f = self.fondo.clone();
        glib::timeout_add_local_once(Duration::from_millis(230), move || {
            if let Some(o) = f.parent().and_downcast::<gtk::Overlay>() {
                o.remove_overlay(&f);
            }
            unsafe {
                let _ = f.steal_data::<Rc<Modal>>("modal");
            }
        });
        for c in self.al_cerrar.borrow().iter() {
            c();
        }
    }

    /// Mientras está bloqueado no se cierra con Esc ni con un clic fuera (trabajo en marcha).
    pub fn bloquear(&self, b: bool) {
        self.bloqueado.set(b);
    }

    pub fn al_cerrar(&self, f: impl Fn() + 'static) {
        self.al_cerrar.borrow_mut().push(Box::new(f));
    }

    pub fn ancho(&self, w: i32) {
        self.tarjeta.set_width_request(w);
    }

    /// Botón que cierra el diálogo.
    pub fn boton_cerrar(self: &Rc<Self>, t: &str) -> gtk::Button {
        let b = boton_texto(t, "secundario");
        let m = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            if let Some(m) = m.upgrade() {
                m.cerrar();
            }
        });
        self.botones.append(&b);
        b
    }

    pub fn boton_principal(&self, t: &str) -> gtk::Button {
        let b = boton_texto(t, "primario");
        self.botones.append(&b);
        b
    }
}

/// Abre un diálogo de cristal con título y subtítulo.
pub fn modal(titulo: &str, sub: &str) -> Rc<Modal> {
    let fondo = gtk::Box::new(gtk::Orientation::Vertical, 0);
    fondo.add_css_class("vr-fondo");
    fondo.set_hexpand(true);
    fondo.set_vexpand(true);
    let tarjeta = gtk::Box::new(gtk::Orientation::Vertical, 12);
    tarjeta.add_css_class("vr-tarjeta");
    tarjeta.set_halign(gtk::Align::Center);
    tarjeta.set_valign(gtk::Align::Center);
    tarjeta.set_width_request(460);
    let interior = gtk::Box::new(gtk::Orientation::Vertical, 12);
    interior.set_margin_top(20);
    interior.set_margin_bottom(18);
    interior.set_margin_start(22);
    interior.set_margin_end(22);
    tarjeta.append(&interior);
    let t = etiqueta(titulo, "titulo-dialogo");
    t.set_xalign(0.0);
    interior.append(&t);
    if !sub.is_empty() {
        let s = etiqueta(sub, "sub-dialogo");
        s.set_xalign(0.0);
        s.set_wrap(true);
        s.set_max_width_chars(60);
        interior.append(&s);
    }
    let cuerpo = gtk::Box::new(gtk::Orientation::Vertical, 10);
    interior.append(&cuerpo);
    let botones = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    botones.set_halign(gtk::Align::End);
    botones.set_margin_top(6);
    interior.append(&botones);
    fondo.append(&tarjeta);

    // Clic fuera de la tarjeta: cerrar.
    let m = Rc::new(Modal { fondo: fondo.clone(), tarjeta: tarjeta.clone(), cuerpo, botones, al_cerrar: RefCell::new(Vec::new()), cerrado: std::cell::Cell::new(false), bloqueado: std::cell::Cell::new(false) });
    MODALES.with(|c| c.set(c.get() + 1));
    let gc = gtk::GestureClick::new();
    let (mw, tw) = (Rc::downgrade(&m), tarjeta.clone());
    gc.connect_released(move |g, _, x, y| {
        let Some(m) = mw.upgrade() else { return };
        let Some(w) = g.widget() else { return };
        let dentro = w
            .compute_point(&tw, &gtk::graphene::Point::new(x as f32, y as f32))
            .is_some_and(|p| p.x() >= 0.0 && p.y() >= 0.0 && p.x() <= tw.width() as f32 && p.y() <= tw.height() as f32);
        if !dentro && !m.bloqueado.get() {
            m.cerrar();
        }
    });
    fondo.add_controller(gc);
    let tecla = gtk::EventControllerKey::new();
    let mw = Rc::downgrade(&m);
    tecla.connect_key_pressed(move |_, k, _, _| {
        if k == gdk::Key::Escape {
            if let Some(m) = mw.upgrade()
                && !m.bloqueado.get()
            {
                m.cerrar();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    fondo.add_controller(tecla);

    if let Some(o) = CAPA.with_borrow(|c| c.clone()) {
        o.add_overlay(&fondo);
        let (f, t) = (fondo.clone(), tarjeta.clone());
        glib::timeout_add_local_once(Duration::from_millis(16), move || {
            f.add_css_class("visible");
            t.add_css_class("visible");
        });
    }
    // Mantener vivo el diálogo mientras esté en pantalla.
    unsafe {
        fondo.set_data("modal", m.clone());
    }
    m
}

/// Pide un texto. `seleccion` = cuántos caracteres seleccionar al principio.
pub fn pedir_texto(titulo: &str, sub: &str, inicial: &str, seleccion: Option<i32>, boton: &str, hecho: impl Fn(String) + 'static) {
    let m = modal(titulo, sub);
    let e = gtk::Entry::new();
    e.set_text(inicial);
    m.cuerpo.append(&e);
    m.boton_cerrar("Cancelar");
    let ok = m.boton_principal(boton);
    let hecho = Rc::new(hecho);
    let (mw, e2, h) = (Rc::downgrade(&m), e.clone(), hecho.clone());
    let aceptar = Rc::new(move || {
        let t = e2.text().to_string();
        if t.trim().is_empty() {
            return;
        }
        if let Some(m) = mw.upgrade() {
            m.cerrar();
        }
        h(t);
    });
    let a = aceptar.clone();
    ok.connect_clicked(move |_| a());
    let a = aceptar.clone();
    e.connect_activate(move |_| a());
    let e3 = e.clone();
    glib::timeout_add_local_once(Duration::from_millis(60), move || {
        e3.grab_focus();
        match seleccion {
            Some(n) => e3.select_region(0, n),
            None => e3.select_region(0, -1),
        }
    });
}

/// Confirmación con un botón peligroso.
pub fn confirmar(titulo: &str, sub: &str, boton: &str, hecho: impl Fn() + 'static) {
    let m = modal(titulo, sub);
    m.boton_cerrar("Cancelar");
    let ok = m.boton_principal(boton);
    ok.add_css_class("peligro");
    let mw = Rc::downgrade(&m);
    ok.connect_clicked(move |_| {
        if let Some(m) = mw.upgrade() {
            m.cerrar();
        }
        hecho();
    });
    let ok2 = ok.clone();
    glib::timeout_add_local_once(Duration::from_millis(60), move || {
        ok2.grab_focus();
    });
}

/// Campo con su rótulo encima.
pub fn campo(rotulo: &str, w: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let l = etiqueta(rotulo, "etiqueta-campo");
    l.set_xalign(0.0);
    b.append(&l);
    b.append(w);
    b.set_hexpand(true);
    b
}

/// Tarjeta seleccionable (icono, nombre, descripción).
pub fn tarjeta(glifo: &str, color: &str, nombre: &str, desc: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("tarjeta");
    let c = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let i = etiqueta("", "icono");
    i.set_markup(&format!("<span foreground='{color}'>{glifo}</span>"));
    i.set_xalign(0.0);
    c.append(&i);
    let n = etiqueta(nombre, "nombre");
    n.set_xalign(0.0);
    c.append(&n);
    if !desc.is_empty() {
        let d = etiqueta(desc, "desc");
        d.set_xalign(0.0);
        d.set_wrap(true);
        c.append(&d);
    }
    b.set_child(Some(&c));
    b
}

pub fn escapar(t: &str) -> String {
    glib::markup_escape_text(t).to_string()
}
