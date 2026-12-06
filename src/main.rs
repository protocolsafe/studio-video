//! Studio vidéo (skill studio-video) : les contrôles qu'une équipe de production ferait à la main.
//! ffmpeg et ffprobe pour la vidéo.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const AIDE: &str = "Studio vidéo (skill studio-video) : les contrôles qu'une équipe de production ferait à la main.

  studio plan     <plan.json>                          vérifie le découpage : durées, débit de voix, rythme, risque diaporama
  studio budget   <plan.json> --tarifs <tarifs.json>   coût estimé des générations payantes, avant toute dépense
  studio planches <vidéo> --dossier <d> [--pas 2]      planches contact PNG (4 x 3 images) pour relire l'image
  studio controle <vidéo> [--plan p.json] [--lufs -14] [--muet]   contrôle technique : format, noir, image figée, silence, sonie
  studio master   <entrée> <sortie> [--lufs -14] [--crf 18]       master de diffusion : sonie en deux passes, H.264 yuv420p, faststart

ffmpeg et ffprobe doivent être installés.
Code de sortie : 0 conforme, 1 défaut trouvé, 2 usage ou fichier invalide.";

const SOURCES: [(&str, &str); 6] = [
    ("genere", "vidéo générée par un modèle"),
    ("image", "image fixe animée (zoom, parallaxe)"),
    ("motion", "motion design (HyperFrames, HTML, GSAP)"),
    ("capture", "capture d'écran ou de site"),
    ("banque", "image d'archive libre de droits"),
    ("tournage", "image fournie par l'utilisateur"),
];
const MOTS_VOIX_PAR_SECONDE: f64 = 2.8; // au-delà, la voix off se bouscule (français posé : 2,3 à 2,6)
const MOTS_ECRAN_PAR_SECONDE: f64 = 3.0; // au-delà, le texte à l'écran ne se lit pas
const PLAN_LONG: f64 = 8.0; // un plan plus long doit vivre (mouvement, action)
const DUREE_MOYENNE_LENTE: f64 = 6.0; // rythme moyen au-delà duquel l'ensemble paraît lent
const PART_IMAGE_MAX: f64 = 0.30; // au-delà, la vidéo devient un diaporama
const TARIFS_VIEUX_JOURS: i64 = 30;

struct Usage(String);
type R<T> = Result<T, Usage>;

fn usage<T>(m: impl Into<String>) -> R<T> {
    Err(Usage(m.into()))
}

/// Nombre affiché comme `{:g}` : au plus `p` chiffres significatifs, sans zéros inutiles.
fn g_p(x: f64, p: i32) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    let dec = (p - 1 - x.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{x:.dec$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

fn g(x: f64) -> String {
    g_p(x, 6)
}

/// Une valeur JSON comme Python l'écrirait avec str() : texte brut, None si absente.
fn aff(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(x) => x.to_string(),
    }
}

/// Une valeur JSON comme Python l'écrirait avec repr() : texte entre apostrophes.
fn repr(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => format!("'{s}'"),
        x => aff(x),
    }
}

fn vide(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => !b,
        Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Object(o)) => o.is_empty(),
    }
}

fn texte<'a>(v: &'a Value, cle: &str) -> &'a str {
    v.get(cle).and_then(Value::as_str).unwrap_or("")
}

fn nombre(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
}

fn lit_json(chemin: &Path) -> R<Value> {
    let brut = fs::read_to_string(chemin).map_err(|e| Usage(format!("{} illisible ({e})", chemin.display())))?;
    serde_json::from_str(&brut).map_err(|e| Usage(format!("{} illisible ({e})", chemin.display())))
}

/// Mots d'un texte : suites de lettres, chiffres, _, apostrophes et traits d'union.
fn mots(t: &str) -> usize {
    let lettre = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '’' | '-');
    let mut n = 0;
    let mut dans = false;
    for c in t.chars() {
        if lettre(c) && !dans {
            n += 1;
        }
        dans = lettre(c);
    }
    n
}

fn plans_de(plan: &Value) -> Vec<&Value> {
    let scenes = plan.get("scenes").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    scenes.iter().flat_map(|s| s.get("plans").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])).collect()
}

struct Stats {
    plans: usize,
    total: f64,
    par_source: BTreeMap<String, f64>,
    duree_moyenne: f64,
}

fn arrondi2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn verifie_plan(plan: &Value) -> (Vec<String>, Vec<String>, Option<Stats>) {
    let (mut err, mut al) = (Vec::new(), Vec::new());
    if !plan.is_object() {
        return (vec!["le plan doit être un objet JSON".into()], al, None);
    }
    if aff(plan.get("titre")).trim().is_empty() || vide(plan.get("titre")) {
        err.push("titre manquant".into());
    }
    let cible = nombre(plan.get("duree_cible")).filter(|c| *c > 0.0);
    if cible.is_none() {
        err.push("duree_cible (secondes) manquante ou nulle".into());
    }
    for k in ["largeur", "hauteur", "ips"] {
        if plan.get("format").and_then(|f| f.get(k)).and_then(Value::as_i64).is_none_or(|x| x <= 0) {
            err.push(format!("format.{k} manquant (entier positif)"));
        }
    }
    let scenes = match plan.get("scenes").and_then(Value::as_array) {
        Some(s) if !s.is_empty() => s,
        _ => {
            err.push("aucune scène".into());
            return (err, al, None);
        }
    };
    let mut ids: HashSet<String> = HashSet::new();
    let (mut total, mut n) = (0.0, 0usize);
    let mut par_source: BTreeMap<String, f64> = BTreeMap::new();
    for scene in scenes {
        let sid = scene.get("id");
        let cle = sid.map_or("null".into(), Value::to_string);
        if vide(sid) || ids.contains(&cle) {
            err.push(format!("scène sans id ou id en double : {}", repr(sid)));
        }
        ids.insert(cle);
        if texte(scene, "intention").trim().is_empty() {
            al.push(format!("{} : pas d'intention (ce que la scène doit faire ressentir)", aff(sid)));
        }
        if vide(scene.get("plans")) {
            err.push(format!("{} : aucun plan", aff(sid)));
        }
    }
    for p in plans_de(plan) {
        let pid = p.get("id");
        let cle = pid.map_or("null".into(), Value::to_string);
        if vide(pid) || ids.contains(&cle) {
            err.push(format!("plan sans id ou id en double : {}", repr(pid)));
            continue;
        }
        ids.insert(cle);
        let pid = aff(pid);
        let d = match nombre(p.get("duree")).filter(|d| *d > 0.0) {
            Some(d) => d,
            None => {
                err.push(format!("{pid} : duree manquante ou nulle"));
                continue;
            }
        };
        let src = texte(p, "source");
        if !SOURCES.iter().any(|(s, _)| *s == src) {
            let noms: Vec<&str> = SOURCES.iter().map(|(s, _)| *s).collect();
            err.push(format!("{pid} : source {} inconnue ({})", repr(p.get("source")), noms.join(", ")));
            continue;
        }
        n += 1;
        total += d;
        *par_source.entry(src.into()).or_insert(0.0) += d;
        if matches!(src, "genere" | "image") {
            if texte(p, "prompt").trim().is_empty() {
                err.push(format!("{pid} : prompt manquant pour une source {src}"));
            }
            if texte(p, "fournisseur").trim().is_empty() {
                err.push(format!("{pid} : fournisseur manquant pour une source {src}"));
            }
        }
        if matches!(src, "banque" | "tournage" | "capture") && vide(p.get("fichier")) && vide(p.get("description")) {
            err.push(format!("{pid} : fichier ou description manquant pour une source {src}"));
        }
        if matches!(src, "genere" | "image" | "banque" | "tournage") && texte(p, "camera").trim().is_empty() {
            al.push(format!("{pid} : mouvement de caméra non précisé (plan figé)"));
        }
        let v = mots(texte(p, "voix"));
        if v > 0 && v as f64 / d > MOTS_VOIX_PAR_SECONDE {
            err.push(format!("{pid} : voix off trop dense ({v} mots en {} s, {} mots/s au plus) : couper le texte ou allonger le plan",
                g(d), g(MOTS_VOIX_PAR_SECONDE)));
        }
        let t = mots(texte(p, "texte_ecran"));
        if t > 0 && t as f64 / d > MOTS_ECRAN_PAR_SECONDE {
            err.push(format!("{pid} : texte à l'écran illisible ({t} mots en {} s)", g(d)));
        }
        if d > PLAN_LONG && matches!(src, "image" | "motion" | "capture") {
            al.push(format!("{pid} : plan de {} s sur une source {src} : prévoir une évolution à l'intérieur du plan", g(d)));
        }
    }
    let mut stats = Stats { plans: n, total: arrondi2(total), par_source: par_source.iter().map(|(k, v)| (k.clone(), arrondi2(*v))).collect(), duree_moyenne: 0.0 };
    if n > 0 {
        stats.duree_moyenne = arrondi2(total / n as f64);
        if total / n as f64 > DUREE_MOYENNE_LENTE {
            al.push(format!("rythme lent : {:.1} s par plan en moyenne", total / n as f64));
        }
        let part = if total > 0.0 { par_source.get("image").copied().unwrap_or(0.0) / total } else { 0.0 };
        if part > PART_IMAGE_MAX {
            err.push(format!("risque diaporama : {:.0}% de la durée en images fixes ({:.0}% au plus)", part * 100.0, PART_IMAGE_MAX * 100.0));
        }
    }
    if let Some(c) = cible {
        if total > 0.0 && (total - c).abs() > 0.10 * c {
            err.push(format!("durée des plans {} s, cible {} s (écart de plus de 10 %)", g(total), g(c)));
        }
    }
    (err, al, Some(stats))
}

fn cmd_plan(a: &Args) -> R<u8> {
    let (err, al, stats) = verifie_plan(&lit_json(&a.position(0)?)?);
    for e in &err {
        println!("ERREUR  {e}");
    }
    for x in &al {
        println!("ALERTE  {x}");
    }
    if let Some(s) = stats {
        let rep: Vec<String> = s.par_source.iter().map(|(k, v)| format!("{k} {} s", g(*v))).collect();
        println!("{} plan(s), {} s, {} s par plan ; {}", s.plans, g(s.total), g(s.duree_moyenne), rep.join(", "));
    }
    if err.is_empty() {
        println!("plan conforme");
    } else {
        println!("{} erreur(s)", err.len());
    }
    Ok(u8::from(!err.is_empty()))
}

/// Jours depuis le 1970-01-01 pour une date civile (algorithme de Howard Hinnant).
fn jours_civils(a: i64, m: i64, j: i64) -> i64 {
    let a = if m <= 2 { a - 1 } else { a };
    let ere = a.div_euclid(400);
    let ae = a - ere * 400;
    let jd = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + j - 1;
    let je = ae * 365 + ae / 4 - ae / 100 + jd;
    ere * 146_097 + je - 719_468
}

fn date_iso(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (a, m, j): (i64, i64, i64) = (t[0..4].parse().ok()?, t[5..7].parse().ok()?, t[8..10].parse().ok()?);
    let jours_mois = [31, if a % 4 == 0 && (a % 100 != 0 || a % 400 == 0) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=12).contains(&m) || j < 1 || j > jours_mois[(m - 1) as usize] {
        return None;
    }
    Some(jours_civils(a, m, j))
}

fn cmd_budget(a: &Args) -> R<u8> {
    let plan = lit_json(&a.position(0)?)?;
    let tarifs = lit_json(Path::new(a.option("tarifs").ok_or_else(|| Usage("--tarifs manque".into()))?))?;
    let vide_obj = Value::Object(Default::default());
    let four = tarifs.get("fournisseurs").unwrap_or(&vide_obj);
    let prises = match tarifs.get("prises_par_plan") {
        None => 3.0,
        Some(v) => match v.as_f64() {
            Some(x) if x >= 1.0 => x,
            _ => return usage("prises_par_plan doit être un nombre au moins égal à 1"),
        },
    };
    let (mut lignes, mut manque, mut total): (HashMap<String, f64>, Vec<String>, f64) = (HashMap::new(), Vec::new(), 0.0);
    for p in plans_de(&plan) {
        let src = texte(p, "source");
        if !matches!(src, "genere" | "image") {
            continue;
        }
        let f = texte(p, "fournisseur");
        let cle = if src == "genere" { "par_seconde" } else { "par_image" };
        let Some(t) = four.get(f).and_then(|t| nombre(t.get(cle))) else {
            manque.push(format!("{} : pas de tarif {cle} pour {}", aff(p.get("id")), repr(p.get("fournisseur"))));
            continue;
        };
        let cout = if src == "genere" { t * nombre(p.get("duree")).unwrap_or(0.0) } else { t } * prises;
        *lignes.entry(f.into()).or_insert(0.0) += cout;
        total += cout;
    }
    let vf = plan.get("son").map(|s| texte(s, "voix_fournisseur")).unwrap_or("");
    let car: usize = plans_de(&plan).iter().map(|p| texte(p, "voix").chars().count()).sum();
    if !vf.is_empty() && car > 0 {
        match four.get(vf).and_then(|t| nombre(t.get("par_1000_caracteres"))) {
            None => manque.push(format!("voix : pas de tarif par_1000_caracteres pour '{vf}'")),
            Some(t) => {
                let cout = t * car as f64 / 1000.0 * 2.0; // deux prises de voix
                *lignes.entry(vf.into()).or_insert(0.0) += cout;
                total += cout;
            }
        }
    }
    for e in &manque {
        println!("ERREUR  {e}");
    }
    let dev = tarifs.get("devise").map_or("USD".into(), |d| aff(Some(d)));
    let mut tri: Vec<(String, f64)> = lignes.into_iter().collect();
    tri.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal).then(x.0.cmp(&y.0)));
    for (f, c) in &tri {
        println!("{f:<28} {c:>9.2} {dev}");
    }
    println!("{:<28} {total:>9.2} {dev} ({} prises par plan généré)", "TOTAL estimé", g(prises));
    let aujourdhui = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64 / 86_400).unwrap_or(0);
    match tarifs.get("date").and_then(Value::as_str).and_then(date_iso) {
        Some(jour) => {
            let age = aujourdhui - jour;
            if age > TARIFS_VIEUX_JOURS {
                let source = tarifs.get("source").map_or("la page des prix".into(), |s| aff(Some(s)));
                println!("ALERTE  tarifs relevés il y a {age} jours : les revérifier sur {source}");
            }
        }
        None => println!("ALERTE  tarifs sans date (AAAA-MM-JJ) : les revérifier avant de dépenser"),
    }
    Ok(u8::from(!manque.is_empty()))
}

fn outil(nom: &str, args: &[String]) -> R<Output> {
    Command::new(nom).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Usage(format!("{nom} introuvable : l'installer (paquet ffmpeg)"))
        } else {
            Usage(format!("{nom} : {e}"))
        }
    })
}

fn debut(t: &str, n: usize) -> String {
    t.trim().chars().take(n).collect()
}

fn sonde(video: &Path) -> R<Value> {
    let a: Vec<String> = ["-v", "error", "-print_format", "json", "-show_streams", "-show_format"].iter().map(|s| s.to_string())
        .chain([video.display().to_string()]).collect();
    let r = outil("ffprobe", &a)?;
    if !r.status.success() {
        return usage(format!("{} illisible par ffprobe : {}", video.display(), debut(&String::from_utf8_lossy(&r.stderr), 200)));
    }
    serde_json::from_slice(&r.stdout).map_err(|e| Usage(format!("réponse de ffprobe illisible : {e}")))
}

fn flux<'a>(info: &'a Value, genre: &str) -> Option<&'a Value> {
    info.get("streams")?.as_array()?.iter().find(|s| texte(s, "codec_type") == genre)
}

fn ips(f: &Value) -> f64 {
    let t = f.get("avg_frame_rate").and_then(Value::as_str).unwrap_or("0/1");
    let (n, d) = t.split_once('/').unwrap_or((t, "1"));
    let (n, d): (f64, f64) = (n.parse().unwrap_or(0.0), d.parse().unwrap_or(1.0));
    if d != 0.0 { n / d } else { 0.0 }
}

fn duree_format(info: &Value) -> f64 {
    info.get("format").map(|f| aff(f.get("duration"))).and_then(|d| d.parse().ok()).unwrap_or(0.0)
}

/// Nombres ([0-9.]+) qui suivent chaque occurrence de `motif`, avec la position qui suit le nombre.
fn apres<'a>(t: &'a str, motif: &'a str) -> impl Iterator<Item = (usize, f64)> + 'a {
    t.match_indices(motif).filter_map(move |(i, _)| {
        let debut = i + motif.len();
        let fin = debut + t[debut..].find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len() - debut);
        t[debut..fin].parse().ok().map(|x| (fin, x))
    })
}

struct Mesure {
    noirs: Vec<(f64, f64)>,
    figes: Vec<(f64, f64)>,
    silences: Vec<(f64, f64)>,
    sonie: Option<Value>,
}

fn mesure(video: &Path, lufs: f64, avec_audio: bool) -> R<Mesure> {
    let mut a: Vec<String> = vec!["-hide_banner".into(), "-nostats".into(), "-i".into(), video.display().to_string(),
        "-vf".into(), "blackdetect=d=0.5:pix_th=0.10,freezedetect=n=-60dB:d=2".into()];
    if avec_audio {
        a.extend(["-af".into(), format!("silencedetect=n=-50dB:d=2,loudnorm=I={lufs}:TP=-1:LRA=11:print_format=json")]);
    }
    a.extend(["-f".into(), "null".into(), "-".into()]);
    let r = outil("ffmpeg", &a)?;
    let e = String::from_utf8_lossy(&r.stderr).into_owned();
    let noirs = apres(&e, "black_start:")
        .filter_map(|(fin, deb)| e[fin..].strip_prefix(" black_end:").and_then(|_| apres(&e[fin..], " black_end:").next()).map(|(_, f)| (deb, f)))
        .collect();
    let debs = apres(&e, "freeze_start: ").map(|x| x.1);
    let figes = debs.zip(apres(&e, "freeze_duration: ").map(|x| x.1)).collect();
    let silences = apres(&e, "silence_end: ")
        .filter_map(|(fin, f)| e[fin..].strip_prefix(" | silence_duration: ").and_then(|_| apres(&e[fin..], " | silence_duration: ").next()).map(|(_, d)| (f - d, d)))
        .collect();
    let sonie = e.find("\"input_i\"").and_then(|i| {
        let o = e[..i].rfind('{')?;
        let f = i + e[i..].find('}')?;
        serde_json::from_str(&e[o..=f]).ok()
    });
    Ok(Mesure { noirs, figes, silences, sonie })
}

fn champ(s: &Value, k: &str) -> f64 {
    aff(s.get(k)).parse().unwrap_or(f64::NAN)
}

fn cmd_controle(a: &Args) -> R<u8> {
    let video = a.position(0)?;
    let lufs = a.flottant("lufs", -14.0)?;
    let info = sonde(&video)?;
    let duree = duree_format(&info);
    let (mut err, mut al) = (Vec::new(), Vec::new());
    let Some(v) = flux(&info, "video") else {
        println!("ERREUR  aucun flux vidéo");
        return Ok(1);
    };
    let au = flux(&info, "audio");
    let (l, h) = (v.get("width").and_then(Value::as_i64).unwrap_or(0), v.get("height").and_then(Value::as_i64).unwrap_or(0));
    let audio = au.map_or("aucun".into(), |x| format!("{} {} Hz", texte(x, "codec_name"), x.get("sample_rate").map_or("?".into(), |s| aff(Some(s)))));
    println!("{l}x{h}, {} ips, {duree:.2} s, {} {}, audio : {audio}", g_p(ips(v), 3), aff(v.get("codec_name")), aff(v.get("pix_fmt")));
    if texte(v, "pix_fmt") != "yuv420p" {
        err.push(format!("pix_fmt {} : yuv420p attendu pour la lecture partout (passer par master)", aff(v.get("pix_fmt"))));
    }
    if au.is_none() && !a.drapeau("muet") {
        err.push("aucune piste son (--muet si c'est voulu)".into());
    }
    if let Some(p) = a.option("plan") {
        let plan = lit_json(Path::new(p))?;
        let fmt = plan.get("format").cloned().unwrap_or(Value::Null);
        let (pl, ph) = (fmt.get("largeur"), fmt.get("hauteur"));
        if nombre(pl) != Some(l as f64) || nombre(ph) != Some(h as f64) {
            err.push(format!("format {l}x{h}, le plan demande {}x{}", aff(pl), aff(ph)));
        }
        if let Some(i) = nombre(fmt.get("ips")).filter(|i| *i != 0.0) {
            if (ips(v) - i).abs() > 0.01 {
                err.push(format!("{} ips, le plan demande {}", g_p(ips(v), 3), aff(fmt.get("ips"))));
            }
        }
        if let (_, _, Some(s)) = verifie_plan(&plan) {
            if s.total > 0.0 && (duree - s.total).abs() > 0.5 {
                err.push(format!("durée {duree:.2} s, les plans totalisent {} s", g(s.total)));
            }
        }
    }
    let m = mesure(&video, lufs, au.is_some())?;
    for (deb, fin) in m.noirs {
        if deb > 0.1 && fin < duree - 0.1 {
            err.push(format!("écran noir de {:.2} s à {deb:.2} s", fin - deb));
        } else if fin - deb > 1.5 {
            err.push(format!("noir de {:.2} s en {} (1,5 s au plus pour un fondu)", fin - deb, if deb <= 0.1 { "ouverture" } else { "fin" }));
        }
    }
    for (deb, d) in m.figes {
        al.push(format!("image figée {d:.2} s à {deb:.2} s : voulu (carton) ou rendu bloqué ?"));
    }
    for (deb, d) in m.silences {
        al.push(format!("silence de {d:.2} s à {deb:.2} s"));
    }
    if let Some(s) = &m.sonie {
        let (i, tp) = (champ(s, "input_i"), champ(s, "input_tp"));
        println!("sonie {i:.1} LUFS (cible {}), crête vraie {tp:.1} dBTP, plage {:.1} LU", g(lufs), champ(s, "input_lra"));
        if (i - lufs).abs() > 1.0 || i.is_nan() {
            err.push(format!("sonie {i:.1} LUFS, cible {} ± 1 (passer par master)", g(lufs)));
        }
        if tp > -1.0 {
            err.push(format!("crête vraie {tp:.1} dBTP, -1 au plus (saturation à la conversion)"));
        }
    }
    for e in &err {
        println!("ERREUR  {e}");
    }
    for x in &al {
        println!("ALERTE  {x}");
    }
    if err.is_empty() {
        println!("vidéo conforme");
    } else {
        println!("{} erreur(s)", err.len());
    }
    Ok(u8::from(!err.is_empty()))
}

fn meme_fichier(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn cmd_master(a: &Args) -> R<u8> {
    let (entree, sortie) = (a.position(0)?, a.position(1)?);
    let lufs = a.flottant("lufs", -14.0)?;
    let crf: u32 = a.option("crf").map_or(Ok(18), |c| c.parse().map_err(|_| Usage("--crf : entier attendu".into())))?;
    if meme_fichier(&entree, &sortie) {
        return usage("la sortie doit être un autre fichier que l'entrée");
    }
    let info = sonde(&entree)?;
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y", "-i"].iter().map(|s| s.to_string()).collect();
    args.push(entree.display().to_string());
    args.extend(["-c:v", "libx264", "-preset", "slow", "-crf"].iter().map(|s| s.to_string()));
    args.push(crf.to_string());
    args.extend(["-pix_fmt", "yuv420p", "-profile:v", "high", "-movflags", "+faststart"].iter().map(|s| s.to_string()));
    if flux(&info, "audio").is_some() {
        let s = mesure(&entree, lufs, true)?.sonie.ok_or_else(|| Usage("mesure de sonie impossible".into()))?;
        let m = |k: &str| aff(s.get(k));
        args.extend([
            "-af".into(),
            format!("loudnorm=I={lufs}:TP=-1:LRA=11:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true",
                m("input_i"), m("input_tp"), m("input_lra"), m("input_thresh"), m("target_offset")),
            "-c:a".into(), "aac".into(), "-b:a".into(), "320k".into(), "-ar".into(), "48000".into(),
        ]);
    } else {
        args.push("-an".into());
    }
    args.push(sortie.display().to_string());
    let r = outil("ffmpeg", &args)?;
    if !r.status.success() {
        eprintln!("{}", debut(&String::from_utf8_lossy(&r.stderr), 400));
        return Ok(1);
    }
    println!("master écrit : {}", sortie.display());
    Ok(0)
}

fn cmd_planches(a: &Args) -> R<u8> {
    let video = a.position(0)?;
    let dossier = PathBuf::from(a.option("dossier").ok_or_else(|| Usage("--dossier manque".into()))?);
    let pas = a.flottant("pas", 2.0)?;
    if pas <= 0.0 {
        return usage("--pas doit être positif");
    }
    fs::create_dir_all(&dossier).map_err(|e| Usage(format!("{} : {e}", dossier.display())))?;
    let duree = duree_format(&sonde(&video)?);
    let args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into(), "-i".into(), video.display().to_string(),
        "-vf".into(), format!("fps=1/{pas},scale=384:-2,tile=4x3"), "-fps_mode".into(), "vfr".into(),
        dossier.join("planche-%02d.png").display().to_string()];
    let r = outil("ffmpeg", &args)?;
    if !r.status.success() {
        eprintln!("{}", debut(&String::from_utf8_lossy(&r.stderr), 400));
        return Ok(1);
    }
    let mut pages: Vec<PathBuf> = fs::read_dir(&dossier).map_err(|e| Usage(e.to_string()))?
        .filter_map(|x| x.ok().map(|x| x.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("planche-") && n.ends_with(".png")))
        .collect();
    pages.sort();
    for (k, p) in pages.iter().enumerate() {
        let deb = k as f64 * 12.0 * pas;
        println!("{} : {} s à {} s, une image toutes les {} s, de gauche à droite", p.display(), g(deb), g(duree.min(deb + 12.0 * pas)), g(pas));
    }
    Ok(0)
}

struct Args {
    positions: Vec<String>,
    options: HashMap<String, String>,
    drapeaux: HashSet<String>,
}

impl Args {
    fn position(&self, i: usize) -> R<PathBuf> {
        self.positions.get(i).map(PathBuf::from).ok_or_else(|| Usage("fichier manquant (--help)".into()))
    }
    fn option(&self, k: &str) -> Option<&str> {
        self.options.get(k).map(String::as_str)
    }
    fn drapeau(&self, k: &str) -> bool {
        self.drapeaux.contains(k)
    }
    fn flottant(&self, k: &str, defaut: f64) -> R<f64> {
        self.option(k).map_or(Ok(defaut), |v| v.parse().map_err(|_| Usage(format!("--{k} : nombre attendu"))))
    }
}

fn lance() -> R<u8> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_default();
    let (n_pos, options, drapeaux): (usize, &[&str], &[&str]) = match cmd.as_str() {
        "plan" => (1, &[], &[]),
        "budget" => (1, &["tarifs"], &[]),
        "planches" => (1, &["dossier", "pas"], &[]),
        "controle" => (1, &["plan", "lufs"], &["muet"]),
        "master" => (2, &["lufs", "crf"], &[]),
        _ => return usage("commande attendue : plan, budget, planches, controle ou master (--help)"),
    };
    let mut a = Args { positions: Vec::new(), options: HashMap::new(), drapeaux: HashSet::new() };
    while let Some(x) = it.next() {
        match x.strip_prefix("--") {
            Some(k) if drapeaux.contains(&k) => {
                a.drapeaux.insert(k.into());
            }
            Some(k) => {
                let (k, v) = match k.split_once('=') {
                    Some((k, v)) => (k.to_string(), v.to_string()),
                    None => (k.to_string(), it.next().ok_or_else(|| Usage(format!("--{k} attend une valeur")))?),
                };
                if !options.contains(&k.as_str()) {
                    return usage(format!("option inconnue pour {cmd} : --{k}"));
                }
                a.options.insert(k, v);
            }
            None => a.positions.push(x),
        }
    }
    if a.positions.len() != n_pos {
        return usage(format!("{cmd} attend {n_pos} fichier(s) (--help)"));
    }
    match cmd.as_str() {
        "plan" => cmd_plan(&a),
        "budget" => cmd_budget(&a),
        "planches" => cmd_planches(&a),
        "controle" => cmd_controle(&a),
        _ => cmd_master(&a),
    }
}

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "-h" || a == "--help") || std::env::args().len() == 1 {
        println!("{AIDE}");
        return ExitCode::SUCCESS;
    }
    match lance() {
        Ok(code) => ExitCode::from(code),
        Err(Usage(m)) => {
            eprintln!("refusé : {m}");
            ExitCode::from(2)
        }
    }
}
