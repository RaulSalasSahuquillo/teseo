//! Formatear unidades extraíbles (USB, tarjetas SD) con UDisks2, como Discos de GNOME.
//!
//! Se habla con UDisks2 por D-Bus: no hace falta ser root (polkit decide y, si hace falta,
//! pide la contraseña) ni lanzar programas. Se formatea la unidad entera: tabla de
//! particiones nueva (MBR, o GPT si pasa de 2 TiB) y una sola partición con el formato
//! elegido, que después se monta.
//!
//! Nunca se ofrecen discos del sistema: solo unidades extraíbles o USB (o tarjetas SD, no
//! eMMC soldados), con medio, que UDisks no marque como de sistema, sin nada montado en
//! rutas del sistema, sin swap activa y sin volúmenes abiertos encima (LVM, RAID, cifrado).

use crate::ui;
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

const UDISKS: &str = "org.freedesktop.UDisks2";
const RAIZ: &str = "/org/freedesktop/UDisks2";

/// Un dispositivo de bloques según UDisks2.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bloque {
    pub ruta: String,
    pub dispositivo: String,
    /// Nodo real (`/dev/dm-0` aunque el preferido sea `/dev/mapper/x`).
    pub nodo: String,
    pub drive: String,
    pub tamano: u64,
    pub tipo_fs: String,
    pub uso: String,
    pub etiqueta: String,
    pub uuid: String,
    pub sistema: bool,
    pub es_particion: bool,
    pub tabla: String,
    pub cifrado_de: String,
    pub montajes: Vec<String>,
    /// Otro dispositivo está construido encima (LVM, RAID, cifrado abierto…).
    pub ocupado: bool,
}

/// Un disco físico según UDisks2.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Disco {
    pub ruta: String,
    pub modelo: String,
    pub serie: String,
    pub tamano: u64,
    /// Extraíble de verdad (Removable, MediaRemovable o USB).
    pub extraible: bool,
    /// Conectado por SDIO: tarjeta SD o eMMC soldado (se distingue mirando sysfs).
    pub sdio: bool,
    pub con_medio: bool,
}

/// Una unidad que se puede formatear: el disco, su bloque entero y sus particiones.
#[derive(Debug, Clone, PartialEq)]
pub struct Unidad {
    pub disco: Disco,
    pub bloque: Bloque,
    pub particiones: Vec<Bloque>,
}

impl Unidad {
    pub fn titulo(&self) -> String {
        let m = if self.disco.modelo.is_empty() { "Unidad".to_string() } else { self.disco.modelo.clone() };
        format!("{m} · {} · {}", crate::archivos::tam_humano(self.bloque.tamano), self.bloque.dispositivo)
    }

    fn bloques(&self) -> impl Iterator<Item = &Bloque> {
        std::iter::once(&self.bloque).chain(self.particiones.iter())
    }

    /// Lo que hay ahora en la unidad, para que se vea qué se va a borrar.
    pub fn contenido(&self) -> String {
        let partes: Vec<String> = if self.particiones.is_empty() { vec![self.bloque.clone()] } else { self.particiones.clone() }
            .iter()
            .filter(|b| !b.tipo_fs.is_empty() || !b.etiqueta.is_empty())
            .map(|b| {
                let n = if b.etiqueta.is_empty() { b.dispositivo.clone() } else { format!("«{}»", b.etiqueta) };
                let f = crate::unidades::nombre_formato(Some(&b.tipo_fs), None, &b.tipo_fs);
                format!("{n} ({f}, {})", crate::archivos::tam_humano(b.tamano))
            })
            .collect();
        if partes.is_empty() { "Sin formato reconocible".into() } else { partes.join(", ") }
    }

    /// Algo de la unidad está montado.
    pub fn montada(&self) -> bool {
        self.bloques().any(|b| !b.montajes.is_empty())
    }

    /// El dispositivo es esta unidad o una de sus particiones.
    pub fn contiene(&self, dispositivo: &str) -> bool {
        let real = canonica(dispositivo);
        self.bloques().any(|b| b.dispositivo == dispositivo || b.nodo == dispositivo || (!real.is_empty() && (canonica(&b.dispositivo) == real || b.nodo == real)))
    }

    /// Huella para saber que sigue siendo la misma unidad con el mismo contenido.
    fn huella(&self) -> String {
        let mut h = format!("{}|{}|{}|{}|{}", self.disco.ruta, self.disco.serie, self.bloque.ruta, self.bloque.tamano, self.bloque.uuid);
        for p in &self.particiones {
            h.push_str(&format!("|{}:{}:{}:{}", p.ruta, p.tamano, p.tipo_fs, p.uuid));
        }
        h
    }
}

/// Ruta real de un nodo de /dev (sigue los enlaces de /dev/mapper, /dev/disk/by-*…).
fn canonica(p: &str) -> String {
    std::fs::canonicalize(p).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Rutas del sistema: si algo de la unidad está montado aquí, no es una unidad de datos.
const RUTAS_SISTEMA: &[&str] = &["/", "/boot", "/boot/efi", "/efi", "/home", "/usr", "/var", "/opt", "/srv", "/root", "/etc", "/nix", "/snap"];

/// Por qué no se debe formatear esta unidad (None = se puede). `swaps` son los nodos
/// reales de /proc/swaps.
pub fn motivo_no_apta(u: &Unidad, swaps: &[String]) -> Option<&'static str> {
    if !u.disco.extraible {
        return Some("No es una unidad extraíble.");
    }
    if !u.disco.con_medio || u.bloque.tamano == 0 {
        return Some("No tiene ningún medio insertado.");
    }
    if u.bloques().any(|b| b.sistema) {
        return Some("El sistema la marca como disco del sistema.");
    }
    if u.bloques().any(|b| b.montajes.iter().any(|m| RUTAS_SISTEMA.contains(&m.trim_end_matches('/').max("/")))) {
        return Some("Tiene montada una parte del sistema.");
    }
    if u.bloques().any(|b| swaps.iter().any(|s| *s == b.dispositivo || (!b.nodo.is_empty() && *s == b.nodo))) {
        return Some("Se usa como memoria de intercambio (swap).");
    }
    if u.bloques().any(|b| b.ocupado || b.uso == "raid" || matches!(b.tipo_fs.as_str(), "LVM2_member" | "linux_raid_member")) {
        return Some("Tiene volúmenes abiertos encima (LVM, RAID o cifrado). Ciérralos antes de formatear.");
    }
    None
}

// ── Lectura de UDisks2 ─────────────────────────────────────────────

fn bytes(v: &glib::Variant) -> String {
    let b: Vec<u8> = v.fixed_array::<u8>().map(|s| s.to_vec()).unwrap_or_default();
    let fin = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..fin]).into_owned()
}

fn propiedad(props: &glib::Variant, clave: &str) -> Option<glib::Variant> {
    glib::VariantDict::new(Some(props)).lookup_value(clave, None)
}

fn texto(props: &glib::Variant, clave: &str) -> String {
    propiedad(props, clave).and_then(|v| v.str().map(String::from)).unwrap_or_default()
}

fn logico(props: &glib::Variant, clave: &str) -> bool {
    propiedad(props, clave).and_then(|v| v.get::<bool>()).unwrap_or(false)
}

fn numero(props: &glib::Variant, clave: &str) -> u64 {
    propiedad(props, clave).and_then(|v| v.get::<u64>()).unwrap_or(0)
}

/// Saca discos y bloques del resultado de `GetManagedObjects` (`a{oa{sa{sv}}}`).
pub fn leer_objetos(objetos: &glib::Variant) -> (Vec<Disco>, Vec<Bloque>) {
    let mut discos = Vec::new();
    let mut bloques = Vec::new();
    for i in 0..objetos.n_children() {
        let par = objetos.child_value(i);
        let ruta = par.child_value(0).str().unwrap_or_default().to_string();
        let ifaces = par.child_value(1);
        let mut mapa: HashMap<String, glib::Variant> = HashMap::new();
        for j in 0..ifaces.n_children() {
            let e = ifaces.child_value(j);
            if let Some(n) = e.child_value(0).str() {
                mapa.insert(n.to_string(), e.child_value(1));
            }
        }
        if let Some(d) = mapa.get("org.freedesktop.UDisks2.Drive") {
            let modelo = [texto(d, "Vendor"), texto(d, "Model")].iter().filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_string()).collect::<Vec<_>>().join(" ");
            let bus = texto(d, "ConnectionBus");
            let serie = [texto(d, "Serial"), texto(d, "Id")].join("|");
            discos.push(Disco {
                ruta: ruta.clone(),
                modelo,
                serie,
                tamano: numero(d, "Size"),
                extraible: logico(d, "Removable") || logico(d, "MediaRemovable") || bus == "usb",
                sdio: bus == "sdio",
                con_medio: logico(d, "MediaAvailable"),
            });
        }
        if let Some(b) = mapa.get("org.freedesktop.UDisks2.Block") {
            let montajes = mapa
                .get("org.freedesktop.UDisks2.Filesystem")
                .and_then(|f| propiedad(f, "MountPoints"))
                .map(|m| (0..m.n_children()).map(|k| bytes(&m.child_value(k))).collect())
                .unwrap_or_default();
            let part = mapa.get("org.freedesktop.UDisks2.Partition");
            let nodo = propiedad(b, "Device").map(|v| bytes(&v)).unwrap_or_default();
            bloques.push(Bloque {
                ruta: ruta.clone(),
                dispositivo: propiedad(b, "PreferredDevice").map(|v| bytes(&v)).filter(|s| !s.is_empty()).unwrap_or_else(|| nodo.clone()),
                nodo,
                drive: texto(b, "Drive"),
                tamano: numero(b, "Size"),
                tipo_fs: texto(b, "IdType"),
                uso: texto(b, "IdUsage"),
                etiqueta: texto(b, "IdLabel"),
                uuid: texto(b, "IdUUID"),
                sistema: logico(b, "HintSystem"),
                es_particion: part.is_some(),
                tabla: part.map(|p| texto(p, "Table")).unwrap_or_default(),
                cifrado_de: texto(b, "CryptoBackingDevice"),
                montajes,
                ocupado: false,
            });
        }
    }
    (discos, bloques)
}

/// Junta discos y bloques en unidades (cada disco con su bloque entero y sus particiones).
/// Los bloques descifrados (LUKS) cuelgan de su partición cifrada y cuentan como de ella.
pub fn unidades(discos: &[Disco], bloques: &[Bloque]) -> Vec<Unidad> {
    let mut out = Vec::new();
    for d in discos {
        let Some(entero) = bloques.iter().find(|b| b.drive == d.ruta && !b.es_particion && (b.cifrado_de.is_empty() || b.cifrado_de == "/")) else {
            continue;
        };
        let mut particiones: Vec<Bloque> = bloques.iter().filter(|b| b.es_particion && b.tabla == entero.ruta).cloned().collect();
        // Lo que está dentro de una partición cifrada abierta.
        let hijos: Vec<Bloque> = bloques
            .iter()
            .filter(|b| !b.cifrado_de.is_empty() && b.cifrado_de != "/" && (b.cifrado_de == entero.ruta || particiones.iter().any(|p| p.ruta == b.cifrado_de)))
            .cloned()
            .collect();
        particiones.extend(hijos);
        particiones.sort_by(|a, b| a.dispositivo.cmp(&b.dispositivo));
        out.push(Unidad { disco: d.clone(), bloque: entero.clone(), particiones });
    }
    out.sort_by(|a, b| a.bloque.dispositivo.cmp(&b.bloque.dispositivo));
    out
}

fn bus() -> Result<gio::DBusConnection, String> {
    gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).map_err(|e| format!("No se puede hablar con el sistema: {}", e.message()))
}

/// Nodos reales en uso como swap.
fn swaps_activas() -> Vec<String> {
    std::fs::read_to_string("/proc/swaps")
        .unwrap_or_default()
        .lines()
        .skip(1)
        .filter_map(|l| l.split_whitespace().next())
        .flat_map(|s| [s.to_string(), canonica(s)])
        .filter(|s| !s.is_empty())
        .collect()
}

/// Nombre del nodo en sysfs (`/dev/sda1` → `sda1`).
fn nombre_sys(nodo: &str) -> Option<String> {
    let real = canonica(nodo);
    let r = if real.is_empty() { nodo.to_string() } else { real };
    Path::new(&r).file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Hay algo construido encima del bloque (LVM, RAID, dm-crypt…).
fn tiene_encima(nodo: &str) -> bool {
    let Some(n) = nombre_sys(nodo) else { return false };
    std::fs::read_dir(format!("/sys/class/block/{n}/holders")).map(|mut d| d.next().is_some()).unwrap_or(false)
}

/// Una tarjeta SD (no un eMMC soldado), según sysfs.
fn es_tarjeta_sd(nodo: &str) -> bool {
    let Some(n) = nombre_sys(nodo) else { return false };
    std::fs::read_to_string(format!("/sys/block/{n}/device/type")).map(|t| t.trim() == "SD").unwrap_or(false)
}

/// Todas las unidades, cada una con el motivo por el que no se puede formatear (si lo hay).
pub fn todas() -> Result<Vec<(Unidad, Option<&'static str>)>, String> {
    let c = bus()?;
    let r = c
        .call_sync(Some(UDISKS), RAIZ, "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None, None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE)
        .map_err(|e| format!("UDisks2 no responde: {}", e.message()))?;
    let (mut discos, mut bloques) = leer_objetos(&r.child_value(0));
    for b in &mut bloques {
        b.ocupado = tiene_encima(&b.nodo);
    }
    // Las tarjetas SD sí son extraíbles; los eMMC soldados (también por SDIO) no.
    for d in &mut discos {
        if d.sdio && !d.extraible
            && let Some(b) = bloques.iter().find(|b| b.drive == d.ruta && !b.es_particion)
        {
            d.extraible = es_tarjeta_sd(&b.nodo);
        }
    }
    let swaps = swaps_activas();
    Ok(unidades(&discos, &bloques).into_iter().map(|u| {
        let m = motivo_no_apta(&u, &swaps);
        (u, m)
    }).collect())
}

/// Unidades que se pueden formatear ahora mismo.
pub fn unidades_aptas() -> Result<Vec<Unidad>, String> {
    Ok(todas()?.into_iter().filter(|(_, m)| m.is_none()).map(|(u, _)| u).collect())
}

// ── Formatos ────────────────────────────────────────────────────────

pub struct Formato {
    /// Tipo para UDisks2 y mkfs.
    pub tipo: &'static str,
    pub nombre: &'static str,
    pub desc: &'static str,
    pub color: &'static str,
    /// Tipo de partición en MBR.
    pub mbr: &'static str,
    /// Tipo de partición en GPT.
    pub gpt: &'static str,
    /// Formato de Linux con dueños por archivo: la raíz se crea a nombre del usuario.
    pub linux: bool,
}

const GPT_DATOS: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
const GPT_LINUX: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";

pub const FORMATOS: &[Formato] = &[
    Formato { tipo: "vfat", nombre: "FAT32", desc: "Funciona en todo (TV, coche, consolas). Archivos de hasta 4 GB.", color: "#a6e3a1", mbr: "0x0c", gpt: GPT_DATOS, linux: false },
    Formato { tipo: "exfat", nombre: "exFAT", desc: "Windows, macOS y Linux. Archivos grandes.", color: "#89dceb", mbr: "0x07", gpt: GPT_DATOS, linux: false },
    Formato { tipo: "ntfs", nombre: "NTFS", desc: "Para Windows. Archivos grandes y permisos.", color: "#89b4fa", mbr: "0x07", gpt: GPT_DATOS, linux: false },
    Formato { tipo: "ext4", nombre: "ext4", desc: "Para Linux. Quedará a tu nombre.", color: "#fab387", mbr: "0x83", gpt: GPT_LINUX, linux: true },
    Formato { tipo: "btrfs", nombre: "Btrfs", desc: "Linux, con instantáneas y compresión.", color: "#cba6f7", mbr: "0x83", gpt: GPT_LINUX, linux: true },
    Formato { tipo: "xfs", nombre: "XFS", desc: "Linux, para archivos muy grandes.", color: "#f5c2e7", mbr: "0x83", gpt: GPT_LINUX, linux: true },
    Formato { tipo: "f2fs", nombre: "F2FS", desc: "Linux, pensado para memorias flash.", color: "#f9e2af", mbr: "0x83", gpt: GPT_LINUX, linux: true },
];

/// Si UDisks2 puede crear este formato; si no, qué programa falta.
fn se_puede(c: &gio::DBusConnection, tipo: &str) -> Result<(), String> {
    let r = c
        .call_sync(Some(UDISKS), &format!("{RAIZ}/Manager"), "org.freedesktop.UDisks2.Manager", "CanFormat", Some(&(tipo,).to_variant()), None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE)
        .map_err(|e| e.message().to_string())?;
    let t = r.child_value(0);
    if t.child_value(0).get::<bool>().unwrap_or(false) {
        Ok(())
    } else {
        let falta = t.child_value(1).str().unwrap_or_default().to_string();
        Err(if falta.is_empty() { "No disponible".into() } else { format!("Falta {falta}") })
    }
}

/// Comprueba el nombre de la unidad para ese formato.
pub fn validar_etiqueta(tipo: &str, e: &str) -> Result<(), String> {
    let (max, en_bytes) = match tipo {
        "vfat" => (11, true),
        "exfat" => (15, false),
        "ntfs" => (32, false),
        "ext4" => (16, true),
        "xfs" => (12, true),
        "btrfs" => (255, true),
        "f2fs" => (512, false),
        _ => (32, false),
    };
    let largo = if en_bytes { e.len() } else { e.encode_utf16().count() };
    if largo > max {
        return Err(format!("Nombre demasiado largo para {tipo}: máximo {max}{}", if en_bytes { " bytes" } else { " caracteres" }));
    }
    if e.chars().any(|c| c.is_control()) {
        return Err("El nombre no puede llevar caracteres de control".into());
    }
    if tipo == "vfat"
        && let Some(c) = e.chars().find(|c| "\"*/:<>?\\|+,.;=[]".contains(*c) || !c.is_ascii())
    {
        return Err(format!("FAT32 no admite «{c}» en el nombre"));
    }
    Ok(())
}

/// Tabla de particiones: MBR salvo que la unidad no quepa (más de 2 TiB).
pub fn tipo_tabla(tamano: u64) -> &'static str {
    if tamano > 2 * 1024 * 1024 * 1024 * 1024 { "gpt" } else { "dos" }
}

// ── Formatear ───────────────────────────────────────────────────────

fn opciones(pares: &[(&str, glib::Variant)]) -> glib::Variant {
    let m: HashMap<String, glib::Variant> = pares.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    m.to_variant()
}

fn llamar(c: &gio::DBusConnection, ruta: &str, iface: &str, metodo: &str, args: glib::Variant, hecho: impl FnOnce(Result<glib::Variant, String>) + 'static) {
    c.call(Some(UDISKS), ruta, iface, metodo, Some(&args), None, gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, i32::MAX, gio::Cancellable::NONE, move |r| {
        hecho(r.map_err(|e| limpiar_error(e.message())))
    });
}

/// Quita el prefijo técnico de los errores de D-Bus y traduce la falta de permiso.
pub fn limpiar_error(m: &str) -> String {
    if m.contains("NotAuthorized") || m.to_lowercase().contains("not authorized") {
        return "Autorización cancelada o denegada.".into();
    }
    match m.strip_prefix("GDBus.Error:").and_then(|r| r.split_once(": ")) {
        Some((_, resto)) => resto.trim().to_string(),
        None => m.trim().to_string(),
    }
}

/// Cómo ha acabado: dónde ha quedado montada y, si no se pudo montar, por qué.
pub struct Fin {
    pub punto: String,
    pub aviso: Option<String>,
}

/// Punto de montaje actual de un sistema de archivos de UDisks2.
fn punto_actual(c: &gio::DBusConnection, ruta: &str) -> Option<String> {
    let r = c
        .call_sync(
            Some(UDISKS),
            ruta,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&("org.freedesktop.UDisks2.Filesystem", "MountPoints").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            3000,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let v = r.child_value(0).as_variant()?;
    (v.n_children() > 0).then(|| bytes(&v.child_value(0))).filter(|s| !s.is_empty())
}

/// Borra la unidad entera y crea una partición con el formato y el nombre dados; luego la
/// monta (o recoge dónde la ha montado el automontaje).
pub fn formatear(u: &Unidad, f: &Formato, etiqueta: &str, hecho: impl FnOnce(Result<Fin, String>) + 'static) {
    let c = match bus() {
        Ok(c) => c,
        Err(e) => return hecho(Err(e)),
    };
    let tabla = tipo_tabla(u.bloque.tamano);
    let tipo_part = if tabla == "gpt" { f.gpt } else { f.mbr }.to_string();
    let ruta_disco = u.bloque.ruta.clone();
    let mut opts_fs = vec![("label", etiqueta.to_variant())];
    if f.linux {
        opts_fs.push(("take-ownership", true.to_variant()));
    }
    let opts_fs = opciones(&opts_fs);
    let fs = f.tipo.to_string();
    let c2 = c.clone();
    // 1. Tabla de particiones nueva (desmonta y cierra lo que hubiera).
    let args = glib::Variant::tuple_from_iter([tabla.to_variant(), opciones(&[("tear-down", true.to_variant())])]);
    let disco = ruta_disco.clone();
    llamar(&c, &disco, "org.freedesktop.UDisks2.Block", "Format", args, move |r| {
        if let Err(e) = r {
            return hecho(Err(format!("No se pudo borrar la unidad: {e}")));
        }
        // 2. Una partición que ocupa todo, ya formateada.
        let args = glib::Variant::tuple_from_iter([
            1_048_576u64.to_variant(),
            0u64.to_variant(),
            tipo_part.to_variant(),
            "".to_variant(),
            opciones(&[]),
            fs.to_variant(),
            opts_fs,
        ]);
        let c3 = c2.clone();
        llamar(&c2, &ruta_disco, "org.freedesktop.UDisks2.PartitionTable", "CreatePartitionAndFormat", args, move |r| {
            let parte = match r {
                Ok(v) => v.child_value(0).str().unwrap_or_default().to_string(),
                Err(e) => return hecho(Err(format!("La unidad se ha borrado, pero no se pudo crear la partición: {e}"))),
            };
            if parte.is_empty() || parte == "/" {
                return hecho(Ok(Fin { punto: String::new(), aviso: None }));
            }
            // 3. Montarla. Si el automontaje (udiskie…) se ha adelantado, vale donde esté.
            let (c4, ruta_parte) = (c3.clone(), parte.clone());
            llamar(&c3, &ruta_parte, "org.freedesktop.UDisks2.Filesystem", "Mount", glib::Variant::tuple_from_iter([opciones(&[])]), move |r| match r {
                Ok(v) => hecho(Ok(Fin { punto: v.child_value(0).str().unwrap_or_default().to_string(), aviso: None })),
                Err(e) => match punto_actual(&c4, &parte) {
                    Some(p) => hecho(Ok(Fin { punto: p, aviso: None })),
                    None => hecho(Ok(Fin { punto: String::new(), aviso: Some(format!("Formateada, pero no se pudo montar: {e}")) })),
                },
            });
        });
    });
}

// ── Diálogo ─────────────────────────────────────────────────────────

/// Diálogo «Formatear unidad». `preferida` = dispositivo (de la unidad o de una de sus
/// particiones) en el que se ha hecho clic; si no se puede formatear, se dice por qué y no
/// se abre el diálogo (nunca se elige otra unidad en su lugar).
pub fn dialogo(preferida: Option<String>, listo: impl Fn(String) + 'static) {
    let todas = match todas() {
        Ok(l) => l,
        Err(e) => return ui::aviso_error(&e),
    };
    if let Some(p) = &preferida {
        match todas.iter().find(|(u, _)| u.contiene(p)) {
            None => return ui::aviso_error("Esta unidad no se puede formatear desde aquí."),
            Some((_, Some(motivo))) => return ui::aviso_error(&format!("No se puede formatear: {motivo}")),
            Some(_) => {}
        }
    }
    let lista: Vec<Unidad> = todas.into_iter().filter(|(_, m)| m.is_none()).map(|(u, _)| u).collect();
    if lista.is_empty() {
        let m = ui::modal("Formatear unidad", "No hay ninguna unidad extraíble conectada. Conecta un USB o una tarjeta y vuelve a intentarlo. Los discos del sistema nunca aparecen aquí.");
        m.boton_cerrar("Cerrar");
        return;
    }
    let inicial = preferida.as_ref().and_then(|p| lista.iter().position(|u| u.contiene(p))).unwrap_or(0);
    let m = ui::modal("Formatear unidad", "Se borrará todo lo que hay en la unidad y quedará con una sola partición con el formato que elijas.");
    m.ancho(620);

    // Unidad
    let nombres: Vec<String> = lista.iter().map(|u| u.titulo()).collect();
    let refs: Vec<&str> = nombres.iter().map(|s| s.as_str()).collect();
    let desplegable = gtk::DropDown::from_strings(&refs);
    desplegable.set_selected(inicial as u32);
    m.cuerpo.append(&ui::campo("UNIDAD", &desplegable));
    let contenido = ui::etiqueta("", "vr-nav");
    contenido.set_xalign(0.0);
    contenido.set_wrap(true);
    m.cuerpo.append(&contenido);

    // Formato
    let c = bus().ok();
    let rejilla = gtk::Grid::new();
    rejilla.set_column_spacing(8);
    rejilla.set_row_spacing(8);
    rejilla.set_column_homogeneous(true);
    let mut tarjetas = Vec::new();
    for (i, f) in FORMATOS.iter().enumerate() {
        let t = ui::tarjeta("\u{f0c7}", f.color, f.nombre, f.desc);
        let disponible = match &c {
            Some(c) => se_puede(c, f.tipo),
            None => Err("UDisks2 no responde".into()),
        };
        if let Err(falta) = disponible {
            t.set_sensitive(false);
            t.set_tooltip_text(Some(&falta));
        }
        rejilla.attach(&t, (i % 4) as i32, (i / 4) as i32, 1, 1);
        tarjetas.push(t);
    }
    m.cuerpo.append(&ui::campo("FORMATO", &rejilla));
    let primero = tarjetas.iter().position(|t| t.is_sensitive());
    let elegido = Rc::new(Cell::new(primero.unwrap_or(0)));
    if let Some(p) = primero {
        tarjetas[p].add_css_class("elegida");
    }

    // Nombre
    let etiqueta = gtk::Entry::new();
    etiqueta.set_placeholder_text(Some("Nombre de la unidad"));
    m.cuerpo.append(&ui::campo("NOMBRE", &etiqueta));
    let error = ui::etiqueta("", "vr-nav");
    error.add_css_class("aviso-escritura");
    error.set_xalign(0.0);
    error.set_wrap(true);
    m.cuerpo.append(&error);

    let seguro = gtk::CheckButton::with_label("Entiendo que se borrará todo lo que hay en esta unidad");
    m.cuerpo.append(&seguro);

    m.boton_cerrar("Cancelar");
    let ok = m.boton_principal("Formatear");
    ok.add_css_class("peligro");

    let lista = Rc::new(lista);
    // Solo referencias débiles a los widgets: el diálogo se libera al cerrarse.
    let actualizar: Rc<dyn Fn()> = Rc::new(glib::clone!(
        #[strong] lista,
        #[strong] elegido,
        #[weak] desplegable,
        #[weak] contenido,
        #[weak] etiqueta,
        #[weak] error,
        #[weak] seguro,
        #[weak] ok,
        #[weak] rejilla,
        move || {
            let Some(u) = lista.get(desplegable.selected() as usize) else { return };
            let mut t = format!("Contiene: {}", u.contenido());
            if u.montada() {
                t.push_str(". Se desmontará antes de formatear.");
            }
            contenido.set_text(&t);
            let f = &FORMATOS[elegido.get()];
            let disponible = rejilla.child_at((elegido.get() % 4) as i32, (elegido.get() / 4) as i32).is_some_and(|w| w.is_sensitive());
            let v = if disponible { validar_etiqueta(f.tipo, etiqueta.text().as_str()) } else { Err("No hay ningún formato disponible (faltan los programas mkfs).".into()) };
            error.set_text(v.as_ref().err().map(|s| s.as_str()).unwrap_or(""));
            error.set_visible(v.is_err());
            ok.set_sensitive(v.is_ok() && seguro.is_active());
        }
    ));
    {
        let u = &lista[inicial];
        let previa = u.particiones.iter().chain(std::iter::once(&u.bloque)).find(|b| !b.etiqueta.is_empty()).map(|b| b.etiqueta.clone());
        let mut n = previa.unwrap_or_else(|| "USB".into());
        if validar_etiqueta(FORMATOS[elegido.get()].tipo, &n).is_err() {
            n = "USB".into();
        }
        etiqueta.set_text(&n);
    }
    let debiles: Rc<Vec<glib::WeakRef<gtk::Button>>> = Rc::new(tarjetas.iter().map(|t| t.downgrade()).collect());
    for (i, t) in tarjetas.iter().enumerate() {
        let (el, ts, a) = (elegido.clone(), debiles.clone(), Rc::downgrade(&actualizar));
        t.connect_clicked(move |_| {
            el.set(i);
            for (j, x) in ts.iter().enumerate() {
                if let Some(x) = x.upgrade() {
                    if j == i {
                        x.add_css_class("elegida");
                    } else {
                        x.remove_css_class("elegida");
                    }
                }
            }
            if let Some(a) = a.upgrade() {
                a();
            }
        });
    }
    let a = Rc::downgrade(&actualizar);
    desplegable.connect_selected_notify(move |_| {
        if let Some(a) = a.upgrade() {
            a();
        }
    });
    let a = Rc::downgrade(&actualizar);
    etiqueta.connect_changed(move |_| {
        if let Some(a) = a.upgrade() {
            a();
        }
    });
    let a = Rc::downgrade(&actualizar);
    seguro.connect_toggled(move |_| {
        if let Some(a) = a.upgrade() {
            a();
        }
    });
    actualizar();
    // `actualizar` vive mientras viva el diálogo.
    let guarda = RefCell::new(Some(actualizar));
    m.al_cerrar(move || {
        guarda.borrow_mut().take();
    });

    let listo = Rc::new(listo);
    let mw = Rc::downgrade(&m);
    let en_marcha = Rc::new(Cell::new(false));
    ok.connect_clicked(glib::clone!(
        #[weak] desplegable,
        #[weak] etiqueta,
        #[weak] seguro,
        move |b| {
            let Some(m) = mw.upgrade() else { return };
            if en_marcha.replace(true) {
                return;
            }
            let u = lista[desplegable.selected() as usize].clone();
            let f = &FORMATOS[elegido.get()];
            let e = etiqueta.text().to_string();
            if validar_etiqueta(f.tipo, &e).is_err() || !seguro.is_active() {
                en_marcha.set(false);
                return;
            }
            // Volver a mirar justo antes: sigue ahí, es la misma, con lo mismo dentro y apta.
            let huella = u.huella();
            let sigue = unidades_aptas().ok().and_then(|l| l.into_iter().find(|x| x.huella() == huella));
            let Some(u) = sigue else {
                m.cerrar();
                return ui::aviso_error("La unidad ya no está o ha cambiado; no se ha tocado nada.");
            };
            b.set_sensitive(false);
            m.cuerpo.set_sensitive(false);
            m.botones.set_sensitive(false);
            m.bloquear(true);
            let espera = ui::etiqueta(&format!("Formateando en {}… No retires la unidad.", f.nombre), "vr-nav");
            espera.set_xalign(0.0);
            let sp = gtk::Spinner::new();
            sp.start();
            let fila = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            fila.append(&sp);
            fila.append(&espera);
            if let Some(p) = m.botones.parent().and_downcast::<gtk::Box>() {
                p.insert_child_after(&fila, Some(&m.cuerpo));
            }
            let (mw2, l, nombre, fname) = (Rc::downgrade(&m), listo.clone(), e.clone(), f.nombre);
            formatear(&u, f, &e, move |r| {
                if let Some(m) = mw2.upgrade() {
                    m.bloquear(false);
                    m.cerrar();
                }
                match r {
                    Ok(fin) => {
                        let n = if nombre.is_empty() { "La unidad".to_string() } else { format!("«{nombre}»") };
                        match &fin.aviso {
                            None => ui::aviso(&format!("{n} está lista en {fname}")),
                            Some(a) => ui::aviso_error(a),
                        }
                        l(fin.punto);
                    }
                    Err(e) => ui::aviso_error(&e),
                }
            });
        }
    ));
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn bloque(ruta: &str, dev: &str, drive: &str) -> Bloque {
        Bloque { ruta: ruta.into(), dispositivo: dev.into(), nodo: dev.into(), drive: drive.into(), tamano: 64_000_000_000, cifrado_de: "/".into(), ..Default::default() }
    }

    fn usb() -> (Vec<Disco>, Vec<Bloque>) {
        let d = Disco { ruta: "/d/usb".into(), modelo: "SanDisk Ultra".into(), tamano: 64_000_000_000, extraible: true, con_medio: true, ..Default::default() };
        let entero = bloque("/b/sda", "/dev/sda", "/d/usb");
        let mut p1 = bloque("/b/sda1", "/dev/sda1", "/d/usb");
        p1.es_particion = true;
        p1.tabla = "/b/sda".into();
        p1.tipo_fs = "ext4".into();
        p1.etiqueta = "TimeShift".into();
        p1.montajes = vec!["/run/media/u/TimeShift".into()];
        (vec![d], vec![entero, p1])
    }

    #[test]
    fn junta_disco_y_particiones() {
        let (d, b) = usb();
        let u = unidades(&d, &b);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].bloque.dispositivo, "/dev/sda");
        assert_eq!(u[0].particiones.len(), 1);
        assert!(u[0].montada());
        assert!(u[0].contenido().contains("TimeShift"));
        assert!(u[0].contiene("/dev/sda1") && u[0].contiene("/dev/sda") && !u[0].contiene("/dev/sdb1"));
        assert!(motivo_no_apta(&u[0], &[]).is_none());
    }

    #[test]
    fn nunca_discos_del_sistema() {
        let (mut d, mut b) = usb();
        d[0].extraible = false;
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some());
        d[0].sdio = true;
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some(), "un eMMC por SDIO no es extraíble");
        d[0].extraible = true;
        b[1].sistema = true;
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some());
        b[1].sistema = false;
        for r in ["/", "/boot/efi", "/home", "/home/"] {
            b[1].montajes = vec![r.into()];
            assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some(), "{r}");
        }
        b[1].montajes = vec![];
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &["/dev/sda1".into()]).is_some());
        d[0].con_medio = false;
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some());
    }

    #[test]
    fn nada_con_volumenes_encima() {
        let (d, mut b) = usb();
        b[1].ocupado = true;
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some(), "holders en sysfs");
        b[1].ocupado = false;
        b[1].tipo_fs = "LVM2_member".into();
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some());
        b[1].tipo_fs = "linux_raid_member".into();
        b[1].uso = "raid".into();
        assert!(motivo_no_apta(&unidades(&d, &b)[0], &[]).is_some());
    }

    #[test]
    fn lo_cifrado_cuenta_como_de_la_unidad() {
        let (d, mut b) = usb();
        let mut claro = bloque("/b/dm0", "/dev/mapper/luks-x", "/");
        claro.nodo = "/dev/dm-0".into();
        claro.cifrado_de = "/b/sda1".into();
        b.push(claro.clone());
        let u = unidades(&d, &b);
        assert_eq!(u.len(), 1);
        assert!(motivo_no_apta(&u[0], &["/dev/dm-0".into()]).is_some(), "swap cifrada por su nodo real");
        let mut b2 = b.clone();
        b2.last_mut().unwrap().montajes = vec!["/".into()];
        assert!(motivo_no_apta(&unidades(&d, &b2)[0], &[]).is_some(), "un LUKS con / dentro no se ofrece");
    }

    #[test]
    fn la_huella_cambia_si_cambia_la_unidad() {
        let (d, b) = usb();
        let u = unidades(&d, &b).remove(0);
        let mut d2 = d.clone();
        d2[0].serie = "OTRO".into();
        assert_ne!(u.huella(), unidades(&d2, &b)[0].huella());
        let mut b2 = b.clone();
        b2[1].tamano = 1;
        assert_ne!(u.huella(), unidades(&d, &b2)[0].huella());
        assert_eq!(u.huella(), unidades(&d, &b)[0].huella());
    }

    #[test]
    fn lee_get_managed_objects() {
        let txt = "{objectpath '/org/freedesktop/UDisks2/drives/X': {'org.freedesktop.UDisks2.Drive': {'Vendor': <'SanDisk'>, 'Model': <'Ultra'>, 'Serial': <'123'>, 'Size': <uint64 100>, 'Removable': <true>, 'MediaAvailable': <true>, 'ConnectionBus': <'usb'>}}, \
                   objectpath '/org/freedesktop/UDisks2/block_devices/sda': {'org.freedesktop.UDisks2.Block': {'Device': <b'/dev/sda'>, 'PreferredDevice': <b'/dev/sda'>, 'Drive': <objectpath '/org/freedesktop/UDisks2/drives/X'>, 'Size': <uint64 100>, 'IdType': <''>, 'IdLabel': <''>, 'HintSystem': <false>, 'CryptoBackingDevice': <objectpath '/'>}, 'org.freedesktop.UDisks2.PartitionTable': {'Type': <'dos'>}}, \
                   objectpath '/org/freedesktop/UDisks2/block_devices/sda1': {'org.freedesktop.UDisks2.Block': {'Device': <b'/dev/sda1'>, 'Drive': <objectpath '/org/freedesktop/UDisks2/drives/X'>, 'Size': <uint64 99>, 'IdType': <'vfat'>, 'IdUsage': <'filesystem'>, 'IdLabel': <'DATOS'>, 'IdUUID': <'AB-CD'>, 'HintSystem': <false>, 'CryptoBackingDevice': <objectpath '/'>}, 'org.freedesktop.UDisks2.Partition': {'Table': <objectpath '/org/freedesktop/UDisks2/block_devices/sda'>}, 'org.freedesktop.UDisks2.Filesystem': {'MountPoints': <[b'/run/media/u/DATOS']>}}}";
        let v = glib::Variant::parse(Some(glib::VariantTy::new("a{oa{sa{sv}}}").unwrap()), txt).unwrap();
        let (d, b) = leer_objetos(&v);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].modelo, "SanDisk Ultra");
        assert!(d[0].extraible && d[0].con_medio && !d[0].sdio);
        let u = unidades(&d, &b);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].bloque.dispositivo, "/dev/sda");
        assert_eq!(u[0].particiones[0].dispositivo, "/dev/sda1");
        assert_eq!(u[0].particiones[0].nodo, "/dev/sda1");
        assert_eq!(u[0].particiones[0].montajes, vec!["/run/media/u/DATOS".to_string()]);
        assert_eq!(u[0].particiones[0].etiqueta, "DATOS");
        assert_eq!(u[0].particiones[0].uuid, "AB-CD");
    }

    #[test]
    fn etiquetas_validas() {
        assert!(validar_etiqueta("vfat", "USB").is_ok());
        assert!(validar_etiqueta("vfat", "DEMASIADOLARGO").is_err());
        assert!(validar_etiqueta("vfat", "A:B").is_err());
        assert!(validar_etiqueta("vfat", "ÑAND").is_err());
        assert!(validar_etiqueta("exfat", "Copias de 2026").is_ok());
        assert!(validar_etiqueta("exfat", "Copias de seguridad").is_err());
        assert!(validar_etiqueta("ext4", "TimeShift").is_ok());
        assert!(validar_etiqueta("ext4", "ñññññññññ").is_err());
        assert!(validar_etiqueta("ntfs", "").is_ok());
    }

    #[test]
    fn errores_legibles() {
        assert_eq!(limpiar_error("GDBus.Error:org.freedesktop.UDisks2.Error.Failed: Error formatting: busy"), "Error formatting: busy");
        assert_eq!(limpiar_error("GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorizedDismissed: Not authorized"), "Autorización cancelada o denegada.");
        assert_eq!(limpiar_error("otra"), "otra");
    }

    #[test]
    fn tabla_segun_tamano() {
        assert_eq!(tipo_tabla(64_000_000_000), "dos");
        assert_eq!(tipo_tabla(4_000_000_000_000), "gpt");
    }
}
