use super::*;
use std::io::{Read, Write};
use std::sync::{mpsc, Arc, Mutex};

fn no_game() -> ViseError {
    ViseError::new("no_game_dir", "Missing game_scarlett_master.exe. Set Game Folder in Settings to the GTA VI 1.0.2.1 folder.")
}

fn translation_paths(dir: &Path, launcher: Option<&Path>, exe: &Path, env: Option<&EnvMap>) -> serde_json::Value {
    let mut configs = vec![dir.join("launcher-config.json")];
    if let Some(root) = launcher { configs.push(root.join("launcher-config.json")); }
    if let Some(root) = dir.parent() { configs.push(root.join("launcher-config.json")); }
    let tequila = path_name_lower(exe).starts_with("tequila");
    configs.extend(vodka_configs(env).into_iter().filter(|p| p.to_string_lossy().to_lowercase().contains("tequila") == tequila));
    configs.iter().find_map(|p| {
        if read_vodka_exe(p).is_some_and(|core| !same_path(&core,exe)) { return None; }
        json_file(p)?.get("paths").cloned()
    }).unwrap_or_default()
}

pub(super) struct LaunchPlan {
    pub target: LaunchTarget,
    pub vars: EnvMap,
    pub darner: bool,
    pub game: Option<PathBuf>,
}

pub(super) fn plan_launch(dir: &Path, exe: Option<&Path>, launcher: Option<&Path>, env: Option<&EnvMap>, saved: Option<&Path>) -> ViseResult<LaunchPlan> {
    let mut target = find_launch_target(dir,exe,launcher,env).ok_or_else(||
        ViseError::new("no_exe",format!("No public runner executable found in {}. Check the launcher installation.",dir.display())))?;
    let name = path_name_lower(&target.path);
    let mut vars = EnvMap::new();
    let mut put = |key: &str, path: &Path| { vars.insert(key.into(),path.to_string_lossy().into_owned()); };
    let darner = matches!(name.as_str(),"darner.exe"|"start-darner.cmd");
    let mut game = None;
    let fallback = || resolve_game_folder(dir,launcher,saved,env);
    if darner {
        let inherited = env_value(env,"DARNER_GAME_DIR").and_then(|p| valid_game_dir(&target.cwd.join(p)));
        if valid_game_dir(&target.cwd).is_none() && inherited.is_none() {
            let g = fallback().ok_or_else(no_game)?;
            put("DARNER_GAME_DIR",&g);
        }
    } else if name == "larp.exe" && is_native_lmb_root(dir) {
        let g = env_value(env,"LARP_GAME_DIR").and_then(|p| valid_game_dir(Path::new(&p)))
            .or_else(|| moonshot_source(dir)).or_else(|| valid_game_dir(dir)).or_else(fallback).ok_or_else(no_game)?;
        put("LARP_GAME_DIR",&g);
        if safe_file(&dir.join("lmb.toml")) && env_value(env,"LARP_CONFIG").is_none() {
            put("LARP_CONFIG",&dir.join("lmb.toml"));
        }
        for (key,field) in [("LARP_DATA_DIR","data_dir"),("LARP_CACHE_DIR","cache_dir")] {
            if env_value(env,key).is_some() { continue; }
            if let Some(p) = toml_path(dir,"lmb.toml","overrides",key)
                .or_else(|| toml_path(dir,"lmb.toml","meta",field)) {
                put(key,&dir.join(p));
            } else if field == "data_dir" && dir.join("data").is_dir() {
                put(key,&dir.join("data"));
            }
        }
    } else if target.kind == "exe" && target.needs_console {
        let paths = translation_paths(dir,launcher,&target.path,env);
        let configured = |key: &str| paths.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|p|dir.join(p));
        let g = saved.and_then(valid_game_dir).or_else(|| valid_game_dir(&configured("gameDir")?))
            .or_else(fallback).ok_or_else(no_game)?;
        target.args = run_args(&g);
        put("LARP_GAME_DIR",&g);
        if translation_core(&name) || name == "larp.exe" {
            let base = dir.parent().filter(|_| path_name_lower(dir) == "bin").unwrap_or(dir);
            for (key,field,default) in [("LARP_CACHE_DIR","cacheDir","cache"), ("LARP_SHADER_REPLACE","shaderReplace","shader-replace")] {
                let path = configured(field).or_else(|| env_value(env,key).map(PathBuf::from))
                    .unwrap_or_else(|| if dir.join(default).is_dir() {dir.join(default)} else {base.join(default)});
                put(key,&path);
            }
            if let Some(data) = configured("dataDir") { put("LARP_DATA_DIR",&data); }
        }
    } else if target.kind != "exe" || target.args == ["-skipToIIS"] {
        if script_game(&target.path).is_some_and(|p| valid_game_dir(&p).is_none()) {
            return Err(ViseError::new("no_game_dir","The launch script points to a missing game_scarlett_master.exe. Correct the path in the script before Play."));
        }
        game = fallback();
        let g = game.as_deref().ok_or_else(no_game)?;
        if name == "launch-revictory.bat" { put("VICTORY_GAME_DIR",g); }
        else if !dir.join("scripts/START_PACKAGE.cmd").is_file() { put("LARP_GAME_DIR",g); }
    }
    Ok(LaunchPlan { target, vars, darner, game })
}

fn write_pointer(path: &Path, game: &Path) -> ViseResult<()> {
    if crate::updater::is_reparse_path(path) { return Err(ViseError::runner("Refusing to replace a linked game pointer.")); }
    let parent = path.parent().unwrap();
    if path.exists() {
        let text = small_text(path).ok_or_else(|| ViseError::runner(format!("Cannot read {}",path.display())))?;
        if same_path(Path::new(text.trim().trim_matches('"')),game) { return Ok(()); }
        let mut bak = tempfile::Builder::new().prefix("vise-game-pointer-").suffix(".bak").tempfile_in(parent)?;
        bak.write_all(&fs::read(path)?)?;
        bak.keep().map_err(|e| e.error)?;
    }
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(game.to_string_lossy().as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e|e.error)?;
    Ok(())
}

pub(super) fn seed_game_dir_files_if_needed(dir: &Path, game: &Path, target: &LaunchTarget) -> ViseResult<()> {
    if dir.join("scripts/START_PACKAGE.cmd").is_file() {
        write_pointer(&dir.join("game-folder.txt"),game)?;
        if dir.join("game-dir.txt").is_file() { write_pointer(&dir.join("game-dir.txt"),game)?; }
    } else if path_name_lower(dir) == "amd" && dir.parent().and_then(macko_runtime).is_some() {
        write_pointer(&dir.parent().unwrap().join("game-dir.txt"),game)?;
    } else if small_text(&target.path).is_some_and(|s| s.to_lowercase().contains("game-dir.txt")) {
        write_pointer(&target.cwd.join("game-dir.txt"),game)?;
    }
    Ok(())
}

fn early_exit(name: &str, code: i32, bytes: &[u8]) -> ViseError {
    let text = String::from_utf8_lossy(bytes);
    let ansi = regex::Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap();
    let clean = ansi.replace_all(&text,"");
    let line = clean.rsplit(['\r','\n']).find_map(|line| {
        let s: String = line.chars().filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).collect();
        let s = s.trim();
        (!s.is_empty()).then(|| if s.chars().count()>320 {format!("{}…",s.chars().take(319).collect::<String>())} else {s.to_owned()})
    }).unwrap_or_else(|| "No diagnostic output. Check the runner log and launcher settings.".into());
    let low = clean.to_lowercase();
    let hint = if [TITLE,"darner_game_dir","larp_game_dir"].iter().any(|k| low.contains(k)) {
        " Set Game Folder in Settings to the directory containing game_scarlett_master.exe."
    } else { "" };
    ViseError::new("early_exit",format!("{name} exited immediately (code {code}). {line}{hint}"))
}

pub(super) fn spawn_watched(mut cmd: Command, name: &str) -> ViseResult<u32> {
    const LIMIT: usize = 16*1024;
    // A shared pipe keeps stdout and stderr in write order. Continue draining
    // after the watch window so a long-running child can never block on output.
    let (mut reader, writer) = std::io::pipe()?;
    cmd.stdout(writer.try_clone()?).stderr(writer);
    let tail = Arc::new(Mutex::new(VecDeque::with_capacity(LIMIT)));
    let output = tail.clone();
    let (tx,rx) = mpsc::channel();
    std::thread::Builder::new().name("runner-output".into()).spawn(move || {
        let mut buf = [0;4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 { break; }
            if Arc::strong_count(&output) > 1 {
                let mut bytes = output.lock().unwrap();
                let excess = (bytes.len()+n).saturating_sub(LIMIT);
                bytes.drain(..excess);
                bytes.extend(&buf[..n]);
            }
        }
        let _ = tx.send(());
    })?;
    let mut child = cmd.spawn().map_err(|e| ViseError::new("spawn",format!("Could not start {name}. {e}")))?;
    drop(cmd);
    let deadline = Instant::now()+Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                // A grandchild may still hold the writer.
                let _ = rx.recv_timeout(Duration::from_millis(150));
                return Err(early_exit(name,status.code().unwrap_or(-1),tail.lock().unwrap().make_contiguous()));
            }
            break;
        }
        if Instant::now() >= deadline { break; }
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(child.id())
}
