"use strict";

const $ = s => document.querySelector(s);

const escapeHtml = s => String(s ?? "").replace(/[&<>"']/g, c => ({
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;"
}[c]));

function read(key, fallback) {
  try {
    return JSON.parse(localStorage.getItem("rpc." + key)) ?? fallback;
  } catch (e) {
    return fallback;
  }
}

function save(key, value) {
  localStorage.setItem("rpc." + key, JSON.stringify(value));
}

const modules = [ [ "home", "Pulpit", "Pulpit" ], [ "tasks", "Procesy", "Menedżer zadań" ], [ "pad", "Gładzik", "Mysz i klawiatura" ], [ "files", "Pliki", "Transfer plików" ], [ "clip", "Schowek", "Synchronizacja schowka" ] ];

const serverTabs=[["home","Stan"],["services","Usługi"],["folders","Foldery"]];

const catalog = [ [ "globe", "Przeglądarka" ], [ "files", "Menedżer plików" ], [ "terminal", "Terminal" ], [ "music", "Odtwarzacz muzyki" ] ];

let screen = read("ready", false) ? "home" : "pair", code = "", online = false, active = read("tasks", [ 0, 1, 2 ]), syncing = read("sync", false);

let folderName = "";
let direction = "send", history = [], clips = [], keyboard = false, typed = "", clipText = "", clipDirection = "send", noticeTimer, point = {
  x: 48,
  y: 42
}, sheetFocus = null, folder = false, notifications = false;

const samples = [ "Notatki.txt", "Plan spotkania.md", "Lista zadań.csv" ];

const action = (name, body, cls = "", attrs = "") => '<button type="button" class="' + cls + '" data-act="' + name + '" ' + attrs + ">" + body + "</button>";

const primary = (name, label, ic = "arrow") => action(name, escapeHtml(label) + icon(ic, 19), "primary");

const status = () => '<span class="status ' + (online ? "online" : "") + '"><i class="dot"></i>' + (online ? "Online · demo" : "Offline") + "</span>";

const header = (title, desc, eyebrow) => '<div class="intro"><div class="eyebrow">' + eyebrow + "</div><h1>" + title + "</h1>" + (desc ? '<p class="sub">' + desc + "</p>" : "") + "</div>";

function toast(message) {
  $("#toast").textContent = message;
  $("#toast").className = "show";
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => $("#toast").className = "", 2600);
}

function nativeCall(name) {
  if (window.Phone && typeof Phone[name] === "function") {
    Phone[name]();
    return true;
  }
  return false;
}

function permissions(value) {
  try {
    const p = JSON.parse(value);
    notifications = p.notifications;
    folder = p.folder;
    folderName = p.folderName || "";
    if (screen === "perms" || screen==="files") render();
  } catch (e) {}
}

window.rpcPermissions = permissions;

function closeSheet() {
  if (!$("#overlay").firstChild) return false;
  $("#overlay").replaceChildren();
  $("#root").inert = false;
  if (sheetFocus?.isConnected) sheetFocus.focus();
  return true;
}

function sheet(title, desc, content) {
  if (!$("#overlay").firstChild) sheetFocus = document.activeElement;
  $("#root").inert = true;
  $("#overlay").innerHTML = '<div class="veil"><section role="dialog" aria-modal="true" aria-labelledby="sheetTitle" class="sheet"><div class="spread"><h2 id="sheetTitle">' + title + "</h2>" + action("close", icon("x"), "iconbtn", 'aria-label="Zamknij"') + '</div><p class="sub">' + desc + '</p><div class="stacks">' + content + "</div></section></div>";
  $("#overlay button").focus();
}

function go(to) {
  if (!(isServer()?serverTabs:modules).some(m => m[0] === to) && ![ "pair", "perms" ].includes(to)) return;
  closeSheet();
  screen = to;
  if(to==="tasks"&&remotePC.paired)refreshTasks();
  if(isServer()&&remotePC.online&&to==="home")sendPC("serverMetrics");
  if(isServer()&&remotePC.online&&to==="services")loadServices();
  if(isServer()&&remotePC.online&&to==="folders")loadFolders();
  window.scrollTo(0, 0);
  render();
}

function topbar(isSetup) {
  const step = screen === "pair" ? 1 : 2;
  const right = isSetup
    ? `<span class="step" aria-label="Krok ${step} z 2"><i></i><i class="${step === 2 ? "complete" : ""}"></i>${step}/2</span>`
    : action("device", icon("wrench", 19), "iconbtn", 'aria-label="Opcje urządzenia"');
  return `<header class="top"><div class="brand">${brand()}</div>${right}</header>`;
}

function navbar() {
  const tabs = (isServer()?serverTabs:modules).map(([id, label]) => action("tab-" + id,
    `<span>${icon(id==="services"?"terminal":id==="folders"?"files":id, 21)}</span>${label}`, "", screen === id ? 'aria-current="page"' : ""));
  return `<nav aria-label="Nawigacja główna">${tabs.join("")}</nav>`;
}

function routeGraphic(first, second) {
  return `<div class="route" aria-hidden="true"><i>${icon(first, 26)}</i><b></b><em>${icon("arrow", 16)}</em><b></b><i>${icon(second, 26)}</i></div>`;
}

function pairing() {
  return `<section class="view onboard">
    <div class="setuphead"><h1>Dodaj <strong>urządzenie.</strong></h1>
    <p class="sub">${pairRole==="server"?"Uruchom agenta na serwerze Linux i wpisz kod z polecenia remotepc-server pair.":"Otwórz RemotePC na komputerze i wpisz kod. Użyj sieci lokalnej lub prywatnego VPN."}</p></div>
    <div class="segments" aria-label="Typ urządzenia">${action("pair-pc","Komputer PC",pairRole==="pc"?"active":"")}${action("pair-server","Serwer Linux",pairRole==="server"?"active":"")}</div>
    <div class="pairbox">${routeGraphic("monitor", "phone")}
      <label for="pairCode">Kod parowania</label>
      <div class="pairinputs">
      <input id="pairCode" class="textinput" type="text" autocomplete="off" autocapitalize="characters" spellcheck="false" maxlength="24" placeholder="ABCD EFGH JKLM NPQR" aria-label="Kod z aplikacji na komputerze" value="${code}"></div>
      <details ${pairHint?"open":""}><summary>Podaj adres IPv4 lub IPv4:port</summary><input class="textinput" id="pcIp" inputmode="url" placeholder="${pairRole==="server"?"np. 192.168.1.50:47442":"np. 192.168.1.8"}" value="${escapeHtml(pairHint)}"></details>
    <p class="sub" role="status">${escapeHtml(pairMessage)}</p>
    </div><div class="bottom">${primary("pair", "Sparuj urządzenie")}${action("skip","Pomiń","skip")}</div></section>`;
}

function updateDigits() {
  const button=$("[data-act=pair]");
  if(button)button.disabled=pairBusy||code.length!==16;
}

function grantRow(i, title, desc, c, granted, btn) {
  return `<article class="permission"><span class="roundicon">${icon(i)}</span><div><h3>${title}</h3>
    <p>${desc}</p>${action(c,granted ? icon("check",16)+(i==="files"?" Folder wybrany":" Włączone") : btn,"compact",granted&&i!=="files"?"disabled":"")}</div></article>`;
}

function permissionPage() {
  return `<section class="view onboard"><div class="setuphead"><h1>Ustaw dostęp<strong>.</strong></h1>
    <p class="sub">Obie zgody są opcjonalne. Możesz do nich wrócić z poziomu pulpitu.</p></div><div class="permissionlist">
    ${grantRow("bell","Powiadomienia","Opcjonalne komunikaty aplikacji na Androidzie.","notify",notifications,"Włącz powiadomienia")}
    ${grantRow("files","Folder odbioru","Wybierz miejsce na pliki odbierane z komputera.","folder",folder,"Wybierz folder")}
    </div><div class="bottom">${primary("finish","Otwórz pulpit")}</div></section>`;
}

function sectionHead(title, trailing="") {
  return `<div class="sectionhead"><h2>${title}</h2>${trailing}</div>`;
}

function padSurface(compact) {
  return `<div class="padframe ${compact?"mini":"full"}"><div class="pad" tabindex="0" aria-label="Gładzik. Użyj palca lub strzałek.">
    <div class="crosshair" aria-hidden="true"></div>
    <span class="pointer" style="left:${point.x}%;top:${point.y}%">${icon("cursor",27)}</span>
    <span class="padlabel">${compact?"Przesuń palcem":"Dotknij, aby kliknąć"}</span>
    </div>${compact?"":`<div class="mousekeys">${action("left","Lewy przycisk")}${action("right","Prawy przycisk")}</div>`}</div>`;
}

function dashboard() {
  const toolRows = [["tasks","Aplikacje",remotePC.paired?"Programy KDE":active.length+" w podglądzie"],["pad","Mysz i klawiatura","Gładzik i pisanie"],
    ["files","Transfer plików","Telefon ↔ PC"],["clip","Schowek",(remotePC.paired?remotePC.sync:syncing)?"Włączony":"Wyłączony"]];
  const tools=toolRows.map(([id,title,sub])=>action("tab-"+id,
    `<span class="tileicon">${icon(id,23)}</span><span class="tiletext"><b>${title}</b><small>${sub}</small></span>${icon("more",15)}`,"tile")).join("");
  const power=[["shutdown","Wyłącz"],["sleep","Uśpij"],["restart","Restart"]].map(([key,label])=>
    action("power-"+key,icon(key,20)+label,"quick",key==="restart"?'aria-label="Uruchom ponownie"':"")).join("");
  return `<div class="homehead"><h1>Pulpit</h1>${remotePC.paired?action("device","Urządzenia","compact"):action("setup-pc","Sparuj komputer","compact")}</div>
    <div class="station"><div class="devicehead"><span class="deviceicon">${icon("monitor",25)}</span>
    <div class="grow">${remotePC.paired?action("device-info",`<small>Specyfikacja ${icon("more",12)}</small><b>${escapeHtml(remotePC.name)}</b>`,"device-link",'aria-label="Specyfikacja urządzenia"'):'<small>Podgląd demonstracyjny</small><h2>Komputer domowy</h2>'}</div>${remotePC.paired?liveStatus():status()}</div>
    <div class="padheader"><h3>Szybki gładzik</h3>${action("tab-pad",icon("expand",16),"enlarge",'aria-label="Powiększ gładzik"')}</div>
    ${padSurface(true)}</div>
    ${sectionHead("Zasilanie")}${!remotePC.online?wakeButton():""}<div class="actions">${power}</div>
    ${sectionHead("Narzędzia")}<div class="tilegrid">${tools}</div>`;
}

function tasks() {
  if(remotePC.paired)return liveTasks();
  const rows=active.map(id=>`<div class="item"><span class="roundicon">${icon(catalog[id][0])}</span>
    <div class="grow"><h3>${catalog[id][1]}</h3></div>${action("end-"+id,icon("x",17),"iconbtn",'aria-label="Zamknij: '+catalog[id][1]+'"')}</div>`).join("");
  return header("Procesy","Zarządzaj aplikacjami w lokalnym podglądzie.","Demo")+
    sectionHead("Uruchomione",'<span class="count">'+active.length+'</span>')+
    `<div class="list">${rows||'<p class="empty">Brak uruchomionych aplikacji.</p>'}</div>`+
    primary("launch","Otwórz aplikację","plus");
}

function pad() {
  return header("Gładzik",remotePC.paired?"Steruj wskaźnikiem w sesji KDE.":"Przesuń palcem, aby poruszyć kursorem w podglądzie.",remotePC.paired?"Komputer":"Demo")+
    padSurface(false)+sectionHead("Klawiatura")+
    action("keyboard",icon("keyboard")+(keyboard?"Schowaj klawiaturę":"Pokaż klawiaturę"),"secondary")+
    (keyboard?`<label class="label" for="typed">${remotePC.paired?"Tekst do wklejenia w aktywnym oknie PC":"Tekst testowy"}</label><textarea class="textinput" id="typed" rows="3" placeholder="Zacznij pisać…">${escapeHtml(typed)}</textarea>${remotePC.paired?onlineButton("paste-pc","Wklej na PC","primary"):""}`:"");
}

function segments(prefix,dir,a,b) {
  return '<div class="segments" role="group" aria-label="Kierunek">'+[["send",a],["receive",b]].map(([v,l])=>
    action(prefix+v,l,dir===v?"active":"",'aria-pressed="'+(dir===v)+'"')).join("")+'</div>';
}

function files() {
  const send=direction==="send";
  return header("Pliki",remotePC.paired?"Sieć lokalna · limit "+(remotePC.features>=3?"5 GB":"32 MiB")+" na plik.":"Wybierz kierunek transferu.",remotePC.paired?"Komputer":"Demo")+segments("dir-",direction,"Telefon → PC","PC → telefon")+
    `<article class="transferbox">${routeGraphic(send?"phone":"monitor",send?"monitor":"phone")}
    <h2>${send?"Wyślij z telefonu":"Odbierz z komputera"}</h2>
    <p class="sub">${remotePC.paired?(send?"Plik trafi do folderu odbioru ustawionego na PC.":"Pobierz plik z folderu udostępnionego przez PC."):(send?"Wybrany plik trafi do historii podglądu.":"Otwórz katalog przykładowych plików na PC.")}</p>
    ${primary(send?"pick":"samples",send?"Wybierz plik":"Przeglądaj pliki","files")}</article>`+
    (remotePC.paired?`<div id="activeTransfer">${transferPanel()}</div><div class="destination"><h3>Folder odbioru na telefonie</h3>
      <p class="sub">${folderName?escapeHtml(folderName):"Android zapyta, gdzie zapisać każdy plik."}</p>
      <div class="spread">${action("folder",folder?"Zmień folder":"Wybierz folder","compact")}
      ${folder?action("clear-folder","Pytaj przy zapisie","compact"):""}</div></div>`:"")+
    sectionHead("Historia",'<span class="count">'+history.length+'</span>')+historyList(history,"Tutaj pojawią się Twoje transfery.");
}

function historyList(list,empty) {
  if(!list.length)return `<div class="empty">${icon("clock",19)}<p>${empty}</p></div>`;
  return '<div class="list">'+list.map(o=>`<div class="item"><span class="roundicon">${icon(o.ic)}</span><div class="grow"><h3>${escapeHtml(o.name)}</h3><small>${escapeHtml(o.note)}</small></div></div>`).join("")+'</div>';
}

function clipboard() {
  if(remotePC.paired)return liveClip();
  return header("Schowek","Przenieś tekst między podglądem telefonu i PC.","Demo")+
    `<div class="switchrow"><span class="roundicon">${icon("swap")}</span><div class="grow"><h3>Synchronizacja</h3>
    <small>${syncing?"Włączona":"Wyłączona"}</small></div>${action("sync","","toggle",'role="switch" aria-label="Synchronizacja schowka" aria-checked="'+syncing+'"')}</div>`+
    segments("clipdir-",clipDirection,"Telefon → PC","PC → telefon")+
    `<label class="label" for="clipText">Tekst do synchronizacji</label>
    <textarea id="clipText" class="textinput" rows="4" placeholder="Wpisz lub wklej tekst…">${escapeHtml(clipText)}</textarea>`+
    action("syncText","Synchronizuj tekst "+icon("arrow",18),"primary",syncing&&clipText.trim()?"":"disabled")+
    sectionHead("Ostatnie wpisy")+historyList(clips,"Historia schowka jest pusta.");
}

function render() {
  const setup = [ "pair", "perms" ].includes(screen);
  document.body.classList.toggle("setup", setup);
  const pages = {
    pair: pairing,
    perms: permissionPage,
    home: isServer()?serverDashboard:dashboard,
    services: servicePage,
    folders: folderPage,
    tasks: tasks,
    pad: pad,
    files: files,
    clip: clipboard
  };
  $("#root").innerHTML = topbar(setup) + (setup ? pages[screen]() : '<section class="view">' + pages[screen]() + "</section>" + navbar());
  updateDigits();
}

function deviceMenu() {
  if(remotePC.paired)return liveMenu();
  sheet("Komputer domowy", "Tryb demonstracyjny pozwala sprawdzić oba stany połączenia.", primary("setup-pc","Dodaj urządzenie","link")+status() + action("connect", online ? "Symuluj rozłączenie" : "Symuluj połączenie", "secondary") + action("permissions", "Uprawnienia Androida", "secondary") + '<span class="subtle">RemotePC · 1.7.0</span>');
}

function addFile(name, dir) {
  history.unshift({
    ic: dir === "send" ? "upload" : "download",
    name: name,
    note: (dir === "send" ? "Telefon → PC" : "PC → telefon") + " · symulacja"
  });
  history = history.slice(0, 30);
  render();
  toast("Dodano do historii podglądu");
}

window.rpcFile = name => {
  if (screen === "files" && typeof name === "string" && name) addFile(name, "send");
};

document.addEventListener("input", e => {
  if (e.target.id === "pcIp") pairHint=e.target.value;
  if (e.target.id === "pairCode") {
    code = e.target.value.toUpperCase().replace(/[^A-HJ-NP-Z2-9]/g, "").slice(0, 16);
    e.target.value = code;
    updateDigits();
  }
  if (e.target.id === "typed") typed = e.target.value;
  if (e.target.id === "clipText") {
    clipText = e.target.value;
    if($("[data-act=syncText]"))$("[data-act=syncText]").disabled = !syncing || !clipText.trim();
  }
});

const powerLabels = {
  shutdown: "Wyłącz",
  sleep: "Uśpij",
  restart: "Uruchom ponownie"
};

function dispatch(a) {
  if(liveDispatch(a))return;
  if (a.startsWith("tab-")) return go(a.slice(4));
  if (a === "skip") {
    if(pairBusy)return;
    online = false;
    code = "";
    go("perms");
    nativeCall("refreshPermissions");
    return;
  }
  if (a === "finish") {
    save("ready", true);
    return go("home");
  }
  if (a === "permissions") {
    go("perms");
    nativeCall("refreshPermissions");
    return;
  }
  if (a === "notify" || a === "folder") {
    if (!nativeCall(a === "notify" ? "notifyAccess" : a)) toast("Wybór jest dostępny w aplikacji Android.");
    return;
  }
  if (a === "device") return deviceMenu();
  if (a === "connect") {
    online = !online;
    closeSheet();
    render();
    toast(online ? "Symulacja połączenia aktywna" : "Symulacja rozłączona");
    return;
  }
  if (a === "close") return closeSheet();
  if (a.startsWith("power-")) {
    const key = a.slice(6);
    return sheet(powerLabels[key] + " komputer?", "Ta akcja zmieni stan urządzenia w podglądzie.", primary("do-" + key, "Potwierdź symulację", key) + action("close", "Anuluj", "secondary"));
  }
  if (a.startsWith("do-")) {
    online = a === "do-restart";
    closeSheet();
    render();
    toast("Zakończono symulację: " + powerLabels[a.slice(3)].toLowerCase());
    return;
  }
  if (a === "launch") return sheet("Otwórz aplikację", "Wybierz aplikację z katalogu demonstracyjnego.", catalog.map(([i, l], id) => action("start-" + id, icon(i, 17) + l + (active.includes(id) ? " · działa" : ""), "secondary", active.includes(id) ? "disabled" : "")).join(""));
  if (a.startsWith("start-")) {
    const id = Number(a.slice(6));
    if (!active.includes(id)) active.push(id);
    save("tasks", active);
    closeSheet();
    render();
    toast("Otwarto aplikację w podglądzie");
    return;
  }
  if (a.startsWith("end-")) {
    const id = Number(a.slice(4));
    return sheet("Zamknij proces?", "Aplikacja „" + catalog[id][1] + "” zniknie z listy testowej.", primary("stop-" + id, "Zamknij proces", "x") + action("close", "Anuluj", "secondary"));
  }
  if (a.startsWith("stop-")) {
    active = active.filter(id => id !== Number(a.slice(5)));
    save("tasks", active);
    closeSheet();
    render();
    return;
  }
  if (a === "keyboard") {
    keyboard = !keyboard;
    render();
    if (keyboard) $("#typed").focus();
    return;
  }
  if (a === "left" || a === "right") {
    toast(a === "left" ? "Lewy klik · podgląd" : "Prawy klik · podgląd");
    return;
  }
  if (a.startsWith("dir-")) {
    direction = a.slice(4);
    render();
    return;
  }
  if (a === "pick") {
    if (!nativeCall("pickFile")) toast("Wybór pliku jest dostępny w APK.");
    return;
  }
  if (a === "samples") return sheet("Pliki komputera", "Przykładowy katalog do testowania transferu.", samples.map((n, i) => action("sample-" + i, icon("document", 17) + n, "secondary")).join(""));
  if (a.startsWith("sample-")) {
    closeSheet();
    addFile(samples[Number(a.slice(7))], "receive");
    return;
  }
  if (a === "sync") {
    syncing = !syncing;
    save("sync", syncing);
    render();
    return;
  }
  if (a.startsWith("clipdir-")) {
    clipDirection = a.slice(8);
    render();
    return;
  }
  if (a === "syncText" && syncing && clipText.trim()) {
    clips.unshift({
      ic: "clip",
      name: clipText.trim(),
      note: (clipDirection === "send" ? "Telefon → PC" : "PC → telefon") + " · symulacja"
    });
    clips = clips.slice(0, 20);
    clipText = "";
    render();
    toast("Zsynchronizowano w podglądzie");
  }
}

document.addEventListener("click", e => {
  if (e.target.classList.contains("veil")) return closeSheet();
  const b = e.target.closest("[data-act]");
  if (b && !b.disabled) dispatch(b.dataset.act);
});

let drag = null;

document.addEventListener("pointerdown", e => {
  const el = e.target.closest(".pad");
  if (!el) return;
  el.setPointerCapture(e.pointerId);
  drag = {
    id: e.pointerId,
    x: e.clientX,
    y: e.clientY,
    moved: false
  };
});

document.addEventListener("pointermove", e => {
  if (!drag || drag.id !== e.pointerId) return;
  const el = $(".pad");
  if (!el) return;
  const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
  movePC(dx,dy);
  point.x = Math.min(94, Math.max(1, point.x + dx / el.clientWidth * 100));
  point.y = Math.min(90, Math.max(1, point.y + dy / el.clientHeight * 100));
  const p = $(".pointer");
  p.style.left = point.x + "%";
  p.style.top = point.y + "%";
  drag.x = e.clientX;
  drag.y = e.clientY;
  if (Math.abs(dx) + Math.abs(dy) > 0) drag.moved = true;
});

document.addEventListener("pointerup", e => {
  if (drag?.id === e.pointerId) {
    if (!drag.moved) dispatch("left");
    drag = null;
  }
});

document.addEventListener("pointercancel", () => drag = null);

function back() {
  if (closeSheet()) return true;
  if (screen==="folders"&&folderPath!=="/") {
    loadFolders(parentFolder());
    return true;
  }
  if (screen === "perms") {
    go(read("ready", false) ? "home" : "pair");
    return true;
  }
  if (![ "pair", "home" ].includes(screen)) {
    go("home");
    return true;
  }
  return false;
}

window.rpcBack = back;

document.addEventListener("keydown", e => {
  if (e.target.classList?.contains("pad")) {
    const offsets = { ArrowLeft: [-3,0], ArrowRight: [3,0], ArrowUp: [0,-4], ArrowDown: [0,4] };
    const delta = offsets[e.key];
    if (delta) {
      e.preventDefault();
      movePC(delta[0]*3,delta[1]*3);
      point.x = Math.min(94,Math.max(1,point.x + delta[0]));
      point.y = Math.min(90,Math.max(1,point.y + delta[1]));
      const cursor = $(".pointer");
      cursor.style.left = point.x + "%";
      cursor.style.top = point.y + "%";
    }
  }
  if (e.key === "Escape") back();
  if (e.key === "Enter" && e.target.id === "pairCode" && code.length === 16) dispatch("pair");
});

render();
nativeCall("remoteState");
nativeCall("refreshPermissions");
