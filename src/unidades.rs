//! Tipo de formato de las unidades montadas y cómo permitir escribir en ellas.
//!
//! El tipo y las opciones salen de `/proc/self/mountinfo`; el nombre bonito del formato
//! (FAT32, exFAT, NTFS…) de la base de datos de udev (`/run/udev/data/b<mayor>:<menor>`),
//! que se puede leer sin permisos. No se lanza ningún proceso para mostrar la información.
//!
//! Hay dos motivos para no poder escribir en una unidad:
//! - Está montada en solo lectura: se vuelve a montar en escritura (`mount -o remount,rw`
//!   con pkexec, o desmontar y montar con udisksctl si es un sistema FUSE como ntfs-3g).
//! - Está montada en escritura pero su carpeta raíz es de otro usuario (lo normal en un USB
//!   formateado en ext4, cuya raíz es de root): se hace tuya la carpeta raíz, sin tocar
//!   nada de lo que hay dentro.

use gtk::gio;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Una línea de `/proc/self/mountinfo` con lo que nos interesa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Montaje {
    pub mayor: u32,
    pub menor: u32,
    pub punto: PathBuf,
    /// Tipo que da el núcleo (`ext4`, `vfat`, `fuseblk`…).
    pub tipo: String,
    /// Dispositivo de origen (`/dev/sda1`).
    pub origen: String,
    pub solo_lectura: bool,
    /// El montaje se pidió en escritura pero el sistema de archivos está en solo lectura:
    /// el núcleo lo ha pasado a ro por errores (`errors=remount-ro`).
    pub con_errores: bool,
}

/// Qué se puede hacer para poder escribir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arreglo {
    /// Ya se puede escribir.
    Ninguno,
    /// Montada en solo lectura: volver a montarla en escritura.
    Remontar,
    /// Montada en escritura, pero la carpeta raíz no es tuya: hacerla tuya.
    HacerMia,
    /// No se puede arreglar desde aquí (por ejemplo, un formato sin dueños por archivo
    /// montado con otro usuario); el texto explica por qué.
    NoSePuede(&'static str),
}

/// Lo que se muestra de una unidad.
#[derive(Debug, Clone)]
pub struct Info {
    pub montaje: Montaje,
    /// Nombre del formato para mostrar (`ext4`, `FAT32`, `exFAT`, `NTFS`…).
    pub formato: String,
    pub escribible: bool,
    pub arreglo: Arreglo,
}

/// Deshace el escape de mountinfo: espacios, tabuladores, saltos y `\` van como `\ooo`.
fn desescapar(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (b[i + 1] - b'0') as u32 * 64 + (b[i + 2] - b'0') as u32 * 8 + (b[i + 3] - b'0') as u32;
            if v <= 255 {
                out.push(v as u8);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Lee una línea de mountinfo. Formato:
/// `id padre mayor:menor raíz punto opciones [campos opcionales…] - tipo origen opciones_sb`
pub fn leer_linea(l: &str) -> Option<Montaje> {
    let (izq, der) = l.split_once(" - ")?;
    let c: Vec<&str> = izq.split(' ').collect();
    if c.len() < 6 {
        return None;
    }
    let (ma, me) = c[2].split_once(':')?;
    let opciones = c[5];
    let mut d = der.split(' ');
    let tipo = d.next()?.to_string();
    let origen = desescapar(d.next().unwrap_or(""));
    let opciones_sb = d.next().unwrap_or("");
    let ro = |o: &str| o.split(',').any(|x| x == "ro");
    Some(Montaje {
        mayor: ma.parse().ok()?,
        menor: me.parse().ok()?,
        punto: PathBuf::from(desescapar(c[4])),
        tipo,
        origen,
        solo_lectura: ro(opciones) || ro(opciones_sb),
        con_errores: !ro(opciones) && ro(opciones_sb),
    })
}

/// El montaje que hay ahora en `punto` (el último, si hay varios apilados).
pub fn montaje_en(texto_mountinfo: &str, punto: &Path) -> Option<Montaje> {
    texto_mountinfo.lines().filter_map(leer_linea).filter(|m| m.punto == punto).last()
}

/// Nombre del formato a partir de lo que dice udev (`ID_FS_TYPE`, `ID_FS_VERSION`) o,
/// si no hay datos, del tipo del núcleo.
pub fn nombre_formato(udev_tipo: Option<&str>, udev_version: Option<&str>, tipo_nucleo: &str) -> String {
    let t = udev_tipo.filter(|t| !t.is_empty()).unwrap_or(match tipo_nucleo {
        "fuseblk" => "",
        "ntfs3" => "ntfs",
        x => x,
    });
    match t {
        "vfat" | "msdos" => match udev_version {
            Some(v @ ("FAT12" | "FAT16" | "FAT32")) => v.to_string(),
            _ => "FAT".into(),
        },
        "exfat" => "exFAT".into(),
        "ntfs" => "NTFS".into(),
        "btrfs" => "Btrfs".into(),
        "xfs" => "XFS".into(),
        "f2fs" => "F2FS".into(),
        "hfsplus" => "HFS+".into(),
        "apfs" => "APFS".into(),
        "iso9660" => "ISO 9660".into(),
        "udf" => "UDF".into(),
        "" => if tipo_nucleo == "fuseblk" { "FUSE".into() } else { tipo_nucleo.into() },
        x => x.into(),
    }
}

/// Formatos que guardan dueño por archivo (en los demás el dueño lo fija el montaje).
pub fn tiene_duenos(tipo_nucleo: &str) -> bool {
    matches!(
        tipo_nucleo,
        "ext2" | "ext3" | "ext4" | "btrfs" | "xfs" | "f2fs" | "jfs" | "reiserfs" | "nilfs2" | "bcachefs" | "zfs"
    )
}

/// Qué hacer para poder escribir, según el montaje y si ahora se puede.
pub fn arreglo(m: &Montaje, escribible: bool) -> Arreglo {
    let de_red = matches!(m.tipo.as_str(), "cifs" | "smb3" | "nfs" | "nfs4" | "sshfs" | "9p" | "davfs")
        || (m.tipo.starts_with("fuse") && !m.origen.starts_with("/dev/"));
    if escribible {
        Arreglo::Ninguno
    } else if m.punto == Path::new("/") {
        Arreglo::NoSePuede("Es la raíz del sistema.")
    } else if de_red {
        Arreglo::NoSePuede("Esta unidad no se puede cambiar desde aquí; vuelve a montarla con permiso de escritura.")
    } else if m.con_errores {
        Arreglo::NoSePuede("El sistema la ha pasado a solo lectura porque tiene errores. Repárala (fsck) antes de escribir en ella.")
    } else if m.solo_lectura {
        if matches!(m.tipo.as_str(), "iso9660" | "udf" | "squashfs" | "erofs") {
            Arreglo::NoSePuede("Este formato es de solo lectura.")
        } else {
            Arreglo::Remontar
        }
    } else if tiene_duenos(&m.tipo) {
        Arreglo::HacerMia
    } else {
        Arreglo::NoSePuede("La unidad está montada para otro usuario; desmóntala y vuelve a conectarla.")
    }
}

/// Lee `ID_FS_TYPE` e `ID_FS_VERSION` de un texto de la base de datos de udev.
pub fn datos_udev(texto: &str) -> (Option<String>, Option<String>) {
    let mut t = None;
    let mut v = None;
    for l in texto.lines() {
        if let Some(x) = l.strip_prefix("E:ID_FS_TYPE=") {
            t = Some(x.to_string());
        } else if let Some(x) = l.strip_prefix("E:ID_FS_VERSION=") {
            v = Some(x.to_string());
        }
    }
    (t, v)
}

fn puede_escribir(p: &Path) -> bool {
    let Ok(c) = CString::new(p.as_os_str().as_bytes()) else { return false };
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

/// Información de la unidad montada en `punto`, si lo es.
pub fn info(punto: &Path) -> Option<Info> {
    let texto = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let m = montaje_en(&texto, punto)?;
    let udev = std::fs::read_to_string(format!("/run/udev/data/b{}:{}", m.mayor, m.menor)).unwrap_or_default();
    let (t, v) = datos_udev(&udev);
    let formato = nombre_formato(t.as_deref(), v.as_deref(), &m.tipo);
    let escribible = puede_escribir(punto);
    let arreglo = arreglo(&m, escribible);
    Some(Info { montaje: m, formato, escribible, arreglo })
}

// ── Acciones ────────────────────────────────────────────────────────

/// Lanza un programa sin shell y avisa al acabar con el error legible, si lo hay.
fn ejecutar(args: &[&str], hecho: impl FnOnce(Result<(), String>) + 'static) {
    let argv: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
    let p = match gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_PIPE) {
        Ok(p) => p,
        Err(e) => return hecho(Err(format!("No se pudo ejecutar {}: {}", args[0], e.message()))),
    };
    let pkexec = args[0] == "pkexec";
    let nombre = args_nombre(&argv);
    let p2 = p.clone();
    p.communicate_utf8_async(None, gio::Cancellable::NONE, move |r| {
        let err = match r {
            Ok((_, e)) => e.map(|e| e.trim().to_string()).unwrap_or_default(),
            Err(e) => e.message().to_string(),
        };
        if p2.is_successful() {
            hecho(Ok(()))
        } else {
            let codigo = if p2.has_exited() { p2.exit_status() } else { -1 };
            let msg = if pkexec && (codigo == 126 || codigo == 127) {
                "Autorización cancelada o denegada.".to_string()
            } else if err.is_empty() {
                format!("{nombre} terminó con código {codigo}")
            } else {
                err
            };
            hecho(Err(msg))
        }
    });
}

fn args_nombre(argv: &[&std::ffi::OsStr]) -> String {
    argv.iter().find(|a| a.to_str() != Some("pkexec")).map(|a| a.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Explica en palabras llanas los fallos más habituales al montar en escritura.
fn explicar(msg: &str) -> String {
    let l = msg.to_lowercase();
    if l.contains("hibernat") || l.contains("unclean") || l.contains("fast restart") || l.contains("inicio rápido") {
        format!("{msg}\n\nWindows dejó la unidad a medio cerrar (hibernación o «inicio rápido»). Arranca Windows y apágalo del todo (Mayús + Apagar), o desactiva el inicio rápido.")
    } else if l.contains("write-protect") || l.contains("write protect") || l.contains("protegid") {
        format!("{msg}\n\nLa unidad tiene la protección contra escritura activada (algunas tarjetas SD tienen un interruptor).")
    } else {
        msg.to_string()
    }
}

/// Vuelve a montar la unidad en escritura.
pub fn remontar(m: &Montaje, hecho: impl FnOnce(Result<(), String>) + 'static) {
    let punto = m.punto.to_string_lossy().into_owned();
    if m.tipo == "fuseblk" || m.tipo.starts_with("fuse") {
        // ntfs-3g y compañía no admiten remount: desmontar y montar con udisks.
        let dev = m.origen.clone();
        if !dev.starts_with("/dev/") {
            return hecho(Err("No se sabe qué dispositivo es esta unidad.".into()));
        }
        let d2 = dev.clone();
        ejecutar(&["udisksctl", "unmount", "-b", &dev], move |r| match r {
            Err(e) => hecho(Err(e)),
            Ok(()) => {
                let d3 = d2.clone();
                ejecutar(&["udisksctl", "mount", "-b", &d2, "-o", "rw"], move |r| match r {
                    Ok(()) => hecho(Ok(())),
                    // No dejarla desmontada: se vuelve a montar como estaba.
                    Err(e) => ejecutar(&["udisksctl", "mount", "-b", &d3], move |r2| {
                        let nota = if r2.is_ok() { "Se ha vuelto a montar en solo lectura." } else { "La unidad ha quedado desmontada." };
                        hecho(Err(format!("{}\n\n{nota}", explicar(&e))))
                    }),
                });
            }
        });
    } else {
        ejecutar(&["pkexec", "mount", "-o", "remount,rw", "--", &punto], move |r| hecho(r.map_err(|e| explicar(&e))));
    }
}

/// Hace tuya la carpeta raíz de la unidad (solo esa carpeta, no lo que contiene).
pub fn hacer_mia(punto: &Path, hecho: impl FnOnce(Result<(), String>) + 'static) {
    let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
    let dueno = format!("{uid}:{gid}");
    let p = punto.to_string_lossy().into_owned();
    ejecutar(&["pkexec", "chown", "--", &dueno, &p], hecho);
}

/// Pide confirmación y deja la unidad lista para escribir; `listo` se llama si ha ido bien.
/// El montaje de un dispositivo, esté donde esté (tras volver a montarlo puede cambiar de sitio).
fn montaje_de(mayor: u32, menor: u32) -> Option<Montaje> {
    let texto = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    texto.lines().filter_map(leer_linea).filter(|m| m.mayor == mayor && m.menor == menor).last()
}

/// La unidad sigue siendo la misma que se mostró y necesita el mismo arreglo.
fn sigue_igual(antes: &Info) -> bool {
    info(&antes.montaje.punto).is_some_and(|i| {
        i.montaje.mayor == antes.montaje.mayor
            && i.montaje.menor == antes.montaje.menor
            && i.montaje.origen == antes.montaje.origen
            && i.arreglo == antes.arreglo
    })
}

pub fn permitir_escritura(info: &Info, nombre: &str, listo: impl Fn() + 'static) {
    let n = nombre.to_string();
    let listo = std::rc::Rc::new(listo);
    let (mayor, menor) = (info.montaje.mayor, info.montaje.menor);
    let fin = move |n: String, l: std::rc::Rc<dyn Fn()>| {
        move |r: Result<(), String>| {
            l();
            match r {
                Ok(()) => match montaje_de(mayor, menor) {
                    Some(m) if puede_escribir(&m.punto) => crate::ui::aviso(&format!("Ya se puede escribir en «{n}»")),
                    Some(_) => crate::ui::aviso_error(&format!(
                        "«{n}» se ha vuelto a montar, pero sigue sin poder escribirse. Si es NTFS, puede que Windows la dejara hibernada; si está en /etc/fstab, revisa sus opciones."
                    )),
                    None => crate::ui::aviso_error(&format!("«{n}» ya no está montada.")),
                },
                Err(e) => crate::ui::aviso_error(&e),
            }
        }
    };
    let antes = info.clone();
    let cambiada = move |l: &std::rc::Rc<dyn Fn()>| {
        crate::ui::aviso_error("La unidad ha cambiado; vuelve a intentarlo.");
        l();
    };
    match info.arreglo.clone() {
        Arreglo::Ninguno => crate::ui::aviso(&format!("Ya se puede escribir en «{n}»")),
        Arreglo::NoSePuede(por) => crate::ui::aviso_error(por),
        Arreglo::Remontar => {
            let m = info.montaje.clone();
            let sub = format!(
                "«{n}» ({}) está montada en solo lectura. Se volverá a montar en escritura; puede pedirte la contraseña de administrador.",
                info.formato
            );
            crate::ui::confirmar("¿Permitir escritura?", &sub, "Montar en escritura", move || {
                let l: std::rc::Rc<dyn Fn()> = listo.clone();
                if sigue_igual(&antes) { remontar(&m, fin(n.clone(), l)) } else { cambiada(&l) }
            });
        }
        Arreglo::HacerMia => {
            let p = info.montaje.punto.clone();
            let sub = format!(
                "«{n}» ({}) está montada en escritura, pero su carpeta raíz es de otro usuario (normalmente root). \
                 Se hará tuya solo esa carpeta; lo que ya hay dentro no cambia de dueño. Pedirá la contraseña de administrador.",
                info.formato
            );
            crate::ui::confirmar("¿Hacer tuya la unidad?", &sub, "Hacer mía", move || {
                let l: std::rc::Rc<dyn Fn()> = listo.clone();
                if sigue_igual(&antes) { hacer_mia(&p, fin(n.clone(), l)) } else { cambiada(&l) }
            });
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const MI: &str = "\
226 44 259:6 / /mnt/windows ro,relatime shared:191 - fuseblk /dev/nvme0n1p3 ro,user_id=0,group_id=0,default_permissions,allow_other,blksize=4096
6198 34 8:1 / /run/media/usuario/TimeShift rw,nosuid,nodev,relatime shared:1098 - ext4 /dev/sda1 rw,errors=remount-ro
7000 34 8:17 / /run/media/usuario/MI\\040USB rw,nosuid,nodev,relatime shared:2 master:1 - vfat /dev/sdb1 rw,uid=1000,gid=1000,fmask=0022
7001 34 8:33 / /run/media/usuario/SD ro,nosuid shared:3 - exfat /dev/sdc1 rw
7002 34 8:33 / /run/media/usuario/SD rw,nosuid shared:4 - exfat /dev/sdc1 rw
";

    #[test]
    fn lee_lineas_con_campos_opcionales_y_espacios() {
        let m = montaje_en(MI, Path::new("/run/media/usuario/MI USB")).unwrap();
        assert_eq!((m.mayor, m.menor), (8, 17));
        assert_eq!(m.tipo, "vfat");
        assert_eq!(m.origen, "/dev/sdb1");
        assert!(!m.solo_lectura);
        let w = montaje_en(MI, Path::new("/mnt/windows")).unwrap();
        assert!(w.solo_lectura);
        assert_eq!(w.tipo, "fuseblk");
        assert!(montaje_en(MI, Path::new("/run/media/usuario")).is_none());
    }

    #[test]
    fn solo_lectura_del_superbloque_cuenta() {
        let m = leer_linea("1 2 8:1 / /x rw,relatime - ext4 /dev/sda1 ro,errors=remount-ro").unwrap();
        assert!(m.solo_lectura);
    }

    #[test]
    fn el_ultimo_montaje_apilado_es_el_que_vale() {
        let m = montaje_en(MI, Path::new("/run/media/usuario/SD")).unwrap();
        assert!(!m.solo_lectura);
    }

    #[test]
    fn desescapa_octales() {
        assert_eq!(desescapar("a\\040b\\011c\\134d"), "a b\tc\\d");
        assert_eq!(desescapar("fin\\04"), "fin\\04");
        assert_eq!(desescapar("\\777x"), "\\777x");
    }

    #[test]
    fn nombres_de_formato() {
        assert_eq!(nombre_formato(Some("vfat"), Some("FAT32"), "vfat"), "FAT32");
        assert_eq!(nombre_formato(None, None, "vfat"), "FAT");
        assert_eq!(nombre_formato(Some("ntfs"), None, "fuseblk"), "NTFS");
        assert_eq!(nombre_formato(None, None, "fuseblk"), "FUSE");
        assert_eq!(nombre_formato(None, None, "ntfs3"), "NTFS");
        assert_eq!(nombre_formato(Some("exfat"), Some("1.0"), "exfat"), "exFAT");
        assert_eq!(nombre_formato(Some("ext4"), Some("1.0"), "ext4"), "ext4");
        assert_eq!(nombre_formato(Some(""), None, "btrfs"), "Btrfs");
    }

    #[test]
    fn lee_udev() {
        let (t, v) = datos_udev("S:disk/by-label/X\nE:ID_FS_LABEL=TimeShift\nE:ID_FS_VERSION=1.0\nE:ID_FS_TYPE=ext4\n");
        assert_eq!(t.as_deref(), Some("ext4"));
        assert_eq!(v.as_deref(), Some("1.0"));
    }

    #[test]
    fn que_arreglo_toca() {
        let ext4 = leer_linea("1 2 8:1 / /x rw - ext4 /dev/sda1 rw").unwrap();
        assert_eq!(arreglo(&ext4, true), Arreglo::Ninguno);
        assert_eq!(arreglo(&ext4, false), Arreglo::HacerMia);
        let ro = leer_linea("1 2 8:1 / /x ro - ext4 /dev/sda1 rw").unwrap();
        assert_eq!(arreglo(&ro, false), Arreglo::Remontar);
        let ntfs = leer_linea("1 2 8:1 / /x ro - fuseblk /dev/sda1 ro").unwrap();
        assert_eq!(arreglo(&ntfs, false), Arreglo::Remontar);
        let iso = leer_linea("1 2 11:0 / /x ro - iso9660 /dev/sr0 ro").unwrap();
        assert!(matches!(arreglo(&iso, false), Arreglo::NoSePuede(_)));
        let fat = leer_linea("1 2 8:1 / /x rw - vfat /dev/sda1 rw,uid=0").unwrap();
        assert!(matches!(arreglo(&fat, false), Arreglo::NoSePuede(_)));
    }

    #[test]
    fn no_se_ofrece_donde_no_debe() {
        let raiz = leer_linea("1 2 259:2 / / rw - ext4 /dev/nvme1n1p2 rw").unwrap();
        assert!(matches!(arreglo(&raiz, false), Arreglo::NoSePuede(_)));
        let sshfs = leer_linea("1 2 0:77 / /run/media/u/x ro - fuse.sshfs u@h:/ ro").unwrap();
        assert!(matches!(arreglo(&sshfs, false), Arreglo::NoSePuede(_)));
        let nfs = leer_linea("1 2 0:78 / /mnt/n ro - nfs4 h:/e ro").unwrap();
        assert!(matches!(arreglo(&nfs, false), Arreglo::NoSePuede(_)));
        let errores = leer_linea("1 2 8:1 / /run/media/u/x rw,nosuid - ext4 /dev/sda1 ro,errors=remount-ro").unwrap();
        assert!(errores.con_errores && errores.solo_lectura);
        assert!(matches!(arreglo(&errores, false), Arreglo::NoSePuede(_)));
        let pedido_ro = leer_linea("1 2 8:1 / /run/media/u/x ro - ext4 /dev/sda1 ro").unwrap();
        assert!(!pedido_ro.con_errores);
        assert_eq!(arreglo(&pedido_ro, false), Arreglo::Remontar);
    }

    #[test]
    fn explica_hibernacion() {
        assert!(explicar("The disk contains an unclean file system (0, 0).").contains("Windows"));
        assert_eq!(explicar("otra cosa"), "otra cosa");
    }
}
