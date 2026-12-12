"use strict";
const remotePC={paired:false,online:false,name:"",sync:false,features:0,limit:33554432,wake:false,waking:false,background:false,apps:[],files:[]};
let pairBusy=false, pairHint="", pairMessage="", moveX=0, moveY=0, motionTimer=0;
function sendPC(op, data={}) {
  if(!remotePC.online){toast("Komputer jest offline.");return}
  Phone.remote(op,JSON.stringify(data));
}
function movePC(dx,dy) {
  if(!remotePC.online)return;
  moveX+=dx;moveY+=dy;
  if(!motionTimer)motionTimer=setTimeout(()=>{
    motionTimer=0;
    if(remotePC.online)sendPC("move",{dx:moveX,dy:moveY});
    moveX=moveY=0;
  },30);
}
function liveStatus(){
  return '<span class="status '+(remotePC.online?'online':'')+'"><i class="dot"></i>'+(remotePC.online?'Online':'Offline')+'</span>';
}
function onlineButton(name,label,cls="secondary"){
  return action(name,label,cls,remotePC.online?"":"disabled");
}
function legacyTasks(){
  const running=remotePC.apps.filter(app=>app.running);
  return header("Aplikacje","Programy obsługiwane w Twojej sesji KDE.","Komputer")+
    sectionHead("Uruchomione",action("refresh-apps",icon("restart",16),"iconbtn",'aria-label="Odśwież listę"'))+
    '<div class="list">'+(running.map(app=>'<div class="item"><span class="roundicon">'+icon("tasks")+'</span><h3 class="grow">'+escapeHtml(app.name)+'</h3>'+
      onlineButton("endapp-"+app.id,icon("x",17),"iconbtn")+'</div>').join("")||'<p class="empty">Brak uruchomionych aplikacji z katalogu.</p>')+'</div>'+
    onlineButton("catalog","Otwórz aplikację "+icon("plus",17),"primary");
}
let taskTab="processes", taskSearch="", taskSort="cpu", taskData={processes:[],apps:[],total:0}, taskReady=false;
let transferView=null;
function taskRows(){
  const query=taskSearch.trim().toLocaleLowerCase("pl");
  if(taskTab==="apps"){
    const apps=taskData.apps.map((app,index)=>({...app,index})).filter(app=>app.name.toLocaleLowerCase("pl").includes(query));
    return apps.map(app=>`<div class="item"><span class="roundicon">${icon("tasks",19)}</span><div class="grow"><h3>${escapeHtml(app.name)}</h3>
      <small>${app.running?"Uruchomiona":""}</small></div>${action("entry-"+app.index,"Otwórz","compact",remotePC.online?"":"disabled")}</div>`).join("");
  }
  const matches=taskData.processes.filter(proc=>proc.name.toLowerCase().includes(query)||String(proc.pid).includes(query));
  const order={cpu:(a,b)=>(b.cpu??-1)-(a.cpu??-1),ram:(a,b)=>b.rss-a.rss,name:(a,b)=>a.name.localeCompare(b.name,"pl")};
  matches.sort(order[taskSort]);
  return matches.map(proc=>`<div class="item proc"><span class="roundicon">${icon("terminal",19)}</span><div class="grow"><h3>${escapeHtml(proc.name)}</h3>
    <small>PID ${proc.pid}</small></div><div class="procmeters"><span>${proc.cpu===null?"—":proc.cpu.toFixed(1)+"%"} CPU</span>
    <span>${(proc.rss/1048576).toFixed(1)} MiB</span></div>${proc.stoppable?action("terminate-"+proc.pid,icon("x",17),"iconbtn",
      'aria-label="Zakończ proces" '+(remotePC.online?"":"disabled")):'<span class="proc-protected" title="Proces chroniony" aria-label="Proces chroniony">'+icon("lock",15)+'</span>'}</div>`).join("");
}
function redrawTasks(){
  const rows=$("#taskRows");
  if(!rows)return;
  rows.innerHTML=taskRows()||'<p class="empty">'+(taskReady?"Brak pasujących wyników.":"Oczekiwanie na listę procesów…")+'</p>';
  const total=$("#processCount");
  if(total)total.textContent=String(taskData.total);
}
function liveTasks(){
  if(remotePC.features<3)return legacyTasks();
  return header("Menedżer zadań","Aplikacje i procesy Twojego użytkownika.","Komputer")+
    sectionHead("Procesy PC",'<span id="processCount" class="count">'+taskData.total+'</span>')+
    `<div class="segments" aria-label="Widok menedżera">${[["processes","Procesy"],["apps","Uruchom aplikację"]].map(([id,label])=>
      action("tasktab-"+id,label,taskTab===id?"active":"",'aria-pressed="'+(taskTab===id)+'"')).join("")}</div>
    <div class="taskfilter"><input type="search" class="textinput" id="taskSearch" aria-label="Szukaj" placeholder="${taskTab==="apps"?"Szukaj aplikacji":"Nazwa procesu lub PID"}" value="${escapeHtml(taskSearch)}">
    ${action("refresh-apps",icon("restart",16),"iconbtn",'aria-label="Odśwież" '+(remotePC.online?"":"disabled"))}</div>
    ${taskTab==="processes"?`<label class="sorttasks">Sortuj <select id="taskSort" class="textinput">${[["cpu","CPU"],["ram","Pamięć"],["name","Nazwa"]].map(([id,label])=>
      '<option value="'+id+'" '+(taskSort===id?"selected":"")+'>'+label+'</option>').join("")}</select></label>`:""}
    <div class="list" id="taskRows">${taskRows()||'<p class="empty">'+(taskReady?"Brak pasujących wyników.":"Oczekiwanie na dane z PC…")+'</p>'}</div>`;
}
function refreshTasks(){
  if(remotePC.online)sendPC(remotePC.features>=3?"tasks":"apps");
}
function transferPanel(){
  if(!transferView)return "";
  const {name,bytes,total}=transferView;
  const amount=bytes?((bytes/1000000).toFixed(1)+" MB"):"Przygotowywanie…";
  const progress=total>0?`value="${Math.min(bytes,total)}" max="${total}"`:"";
  return `<div class="transferstatus"><h3>${escapeHtml(name)}</h3><div class="spread"><small>${amount}</small>${action("cancel-transfer","Anuluj","compact")}</div><progress aria-label="Postęp transferu" ${progress}></progress></div>`;
}
function wakeButton(){
  return remotePC.paired?action("wake-pc",icon("shutdown",18)+(remotePC.waking?" Wybudzanie…":" Włącz komputer"),
    "secondary wakebutton",remotePC.waking?"disabled":""):"";
}

let deviceTab="normal", inventory=null;
function compactInventory(data){
  const labels=["Procesor","Karta graficzna","RAM","Dysk","System"];
  const clean=rows=>Array.isArray(rows)&&rows.length===5&&labels.every((label,i)=>rows[i]?.[0]===label);
  if(clean(data.normal)&&clean(data.models))return data;
  // Accept the richer reply from Fedora 1.4 until the desktop is updated.
  const normal=Object.fromEntries(data.normal||[]), models=Object.fromEntries(data.models||[]);
  const graphics=(data.models||[]).filter(([name])=>/VGA|3D|Display|GPU/.test(name)).map(([,value])=>value);
  const disks=(data.models||[]).filter(([name])=>/ · (sata|ata|nvme|usb|scsi|dysk|sas)$/.test(name)).map(([,value])=>value);
  const memory=(data.models||[]).filter(([name])=>/^(DIMM|BANK|Moduły RAM)/i.test(name)).map(([,value])=>value);
  const summary=[
    [normal["Rdzenie fizyczne"]&&normal["Rdzenie fizyczne"]+" rdzeni",normal["Logiczne CPU"]&&normal["Logiczne CPU"]+" wątków"].filter(Boolean).join(" · "),
    graphics.length?String(graphics.length):"",normal["RAM dostępny dla systemu"],
    disks.map(disk=>disk.split(" · ").at(-1)).join(" + ")||normal["Wykryte dyski"],normal["System"]];
  const detailed=[models["Procesor"],graphics.join("\n"),[summary[2],...memory].filter(Boolean).join("\n"),disks.join("\n"),normal["System"]];
  return {normal:labels.map((label,i)=>[label,summary[i]||"Brak danych"]),
    models:labels.map((label,i)=>[label,detailed[i]||"Brak danych"])};
}
function deviceRows(rows){
  return rows.map(([key,value])=>`<div class="specrow"><dt>${escapeHtml(key)}</dt><dd>${escapeHtml(value)}</dd></div>`).join("");
}
function devicePanel(){
  const tabs=[["normal","Ogólne"],["models","Dokładne modele"]].map(([key,title])=>
    action("device-tab-"+key,title,deviceTab===key?"active":"",'aria-pressed="'+(deviceTab===key)+'"')).join("");
  const message=!remotePC.online?"Komputer jest offline.":remotePC.features<4?"Zaktualizuj RemotePC na komputerze.":"Odczytuję specyfikację…";
  const values=inventory?'<dl class="specs">'+deviceRows(inventory[deviceTab]||[])+'</dl>':'<p class="sub">'+message+'</p>';
  return `<div class="segments" aria-label="Zakładki urządzenia">${tabs}</div><div id="device-details">${values}</div>`;
}
function showDevice(){
  sheet(escapeHtml(remotePC.name),isServer()?"Specyfikacja serwera":"Specyfikacja komputera",devicePanel());
  if(remotePC.online&&remotePC.features>=4)sendPC("deviceInfo");
}
function getDeviceDetails(){
  const panel=$("#device-details");
  if(panel&&inventory)panel.innerHTML='<dl class="specs">'+deviceRows(inventory[deviceTab]||[])+'</dl>';
}


function liveClip(){
  return header("Schowek","Automatyczna synchronizacja tekstu z komputerem.","Komputer")+
    '<div class="switchrow"><span class="roundicon">'+icon("swap")+'</span><div class="grow"><h3>Automatyczna synchronizacja</h3><small>'+
    (remotePC.sync?"Włączona":"Wyłączona")+'</small></div>'+action("sync","","toggle",'role="switch" aria-label="Synchronizacja schowka" aria-checked="'+remotePC.sync+'"')+'</div>'+
    '<div class="switchrow"><div class="grow"><h3>Odbieraj z PC w tle</h3><small>'+
    (remotePC.background?"Włączone · nowe kopie z PC trafiają do schowka":"Działa przy włączonym ekranie")+'</small></div>'+
    action("clip-background","","toggle",'role="switch" aria-label="Odbieraj z PC w tle" aria-checked="'+remotePC.background+'"')+'</div>'+
    '<div class="destination"><h3>Wyślij z innej aplikacji</h3><p class="sub">Po skopiowaniu tekstu dotknij kafelka „Wyślij schowek na PC” w szybkich ustawieniach telefonu.</p>'+
    action("clip-tile","Dodaj kafelek","compact")+'</div>'+
    (remotePC.sync?segments("clipdir-",clipDirection,"Telefon → PC","PC → telefon")+
    (clipDirection==="send"?'<label class="label" for="clipText">Tekst do wysłania</label><textarea class="textinput" id="clipText" maxlength="12000" rows="3">'+escapeHtml(clipText)+'</textarea>'+
    action("own-clip","Wstaw ze schowka telefonu","secondary")+onlineButton("clip-send","Wyślij na komputer","primary"):
    onlineButton("clip-get","Skopiuj tekst z PC","primary")):"");
}
let pairRole="pc";
let serverData=null, serverServices=null, pendingService=null;
let servicePageIndex=0, servicesMore=false, servicesBusy=false, serviceError="";
let folderPath="/", folderPageIndex=0, folderResult=null, folderError="", folderBusy=false;
function isServer(){return remotePC.paired&&remotePC.role==="server"}
function devicePicker(){
  const entries=(remotePC.devices||[]).map(device=>{
    const assigned=device.id===remotePC.id;
    const label=device.role==="server"?"Serwer":"PC";
    return action("use-device-"+device.id,`<span class="roundicon">${icon(device.role==="server"?"terminal":"monitor",18)}</span><span class="grow">
      <strong>${escapeHtml(device.name)}</strong><small>${label} · ${escapeHtml(device.ip)}${assigned?" · wybrano":""}</small>
      </span>${assigned?icon("check",16):icon("more",14)}`,"item device-choice");
  }).join("");
  sheet("Urządzenia","Wybierz zapisany komputer.",
    entries+primary("setup-pc","Dodaj urządzenie","plus")+
    action("check-update","Sprawdź aktualizację","primary")+
    action("github-access","Dostęp do GitHub","secondary")+
    action("permissions","Uprawnienia Androida","secondary")+
    (remotePC.paired?action("unpair","Usuń wybrane urządzenie","secondary"):"")+
    '<small>RemotePC · 2.1.0</small>');
}

function bytes(value){
  const n=Number(value)||0;
  if(n>=1073741824)return (n/1073741824).toFixed(1)+" GiB";
  return Math.round(n/1048576)+" MiB";
}
function uptime(seconds){
  let mins=Math.floor((Number(seconds)||0)/60);
  const days=Math.floor(mins/1440);
  mins%=1440;
  return (days?days+" d ":"")+Math.floor(mins/60)+" h "+(mins%60)+" min";
}
function meter(label,used,total){
  if(!total)return `<div class="frame"><h3>${label}</h3><span>Brak danych</span></div>`;
  return `<div class="frame server-stat"><h3>${label}</h3><strong>${bytes(used)} / ${bytes(total)}</strong>
    <progress aria-label="${label}" value="${Math.min(used,total)}" max="${total}"></progress></div>`;
}
function serverSummary(){
  return serverData?`<div class="tilegrid server-grid"><div class="frame server-stat"><h3>Czas pracy</h3><strong>${uptime(serverData.uptime)}</strong></div>
    <div class="frame server-stat"><h3>Obciążenie CPU</h3><strong>${(serverData.load||[]).map(n=>Number(n).toFixed(2)).join(" / ")}</strong>
    <small>1, 5 i 15 min · ${Number(serverData.threads)||0} wątków</small></div>
    ${meter("Pamięć RAM",serverData.memoryUsed,serverData.memoryTotal)}
    ${meter("Dysk plików",serverData.diskUsed,serverData.diskTotal)}</div>`:
    '<p class="empty">'+(remotePC.online?"Odczyt bieżącego stanu…":"Dane pojawią się po połączeniu z serwerem.")+'</p>';
}
function serverDashboard(){
  return `<div class="homehead"><h1>Serwer</h1>${action("device", "Urządzenia", "compact")}</div>
    <div class="station"><div class="devicehead"><span class="deviceicon">${icon("terminal",23)}</span><div class="grow">
    ${action("device-info",`<small>Specyfikacja ${icon("more",12)}</small><b>${escapeHtml(remotePC.name)}</b>`,"device-link")}
    <small>${escapeHtml(remotePC.address||"")}</small>
    </div>${liveStatus()}</div></div>
    <div id="server-summary">${serverSummary()}</div>
    <div class="stacks">${action("ssh","Połącz przez SSH "+icon("terminal",18),"primary")}
    ${action("tab-services","Usługi i logi "+icon("terminal",18),"secondary")}
    ${action("tab-folders","Foldery systemowe "+icon("files",18),"secondary")}</div>`;
}
function serviceStatus(status){
  const states={active:"Aktywna",inactive:"Zatrzymana",failed:"Błąd",activating:"Uruchamianie",deactivating:"Zatrzymywanie",reloading:"Przeładowanie"};
  return states[status]||"Stan nieznany";
}
function servicePage(){
  const rows=(serverServices||[]).map((service,i)=>{
    const buttons=(service.logs!==false?onlineButton("service-logs-"+i,"Logi","compact"):"")+
      (service.control?["start","stop","restart"].map((op,j)=>onlineButton("service-"+op+"-"+i,["Uruchom","Zatrzymaj","Restart"][j],"compact")).join(""):"");
    return `<article class="frame server-service"><div class="spread"><h3>${escapeHtml(service.unit)}</h3>
      <span class="status ${service.status==="active"?"online":""}"><i class="dot"></i>${serviceStatus(service.status)}</span></div>
      <small>${service.scope==="user"?"Usługa użytkownika":"Usługa systemowa"}${service.substatus?" · "+escapeHtml(service.substatus):""}</small>
      ${buttons?'<div class="actions">'+buttons+'</div>':""}</article>`;
  }).join("");
  const message=!remotePC.online?"Serwer jest offline.":serviceError|| (servicesBusy?"Pobieranie usług…":rows?"":"Brak usług do wyświetlenia.");
  return header("Usługi","Jednostki systemowe i użytkownika z systemd.","Serwer")+
    action("server-refresh","Odśwież "+icon("restart",16),"secondary",remotePC.online&&!servicesBusy?"":"disabled")+
    (message?'<p class="empty" role="status">'+escapeHtml(message)+'</p>':"")+
    rows+serverPages("services",servicePageIndex,servicesMore,servicesBusy);
}
function serverPages(section,page,more,busy){
  if(!page&&!more)return "";
  const button=(side,label,available)=>action(section+"-"+side,label,"compact",available&&remotePC.online&&!busy?"":"disabled");
  return '<div class="actions">'+button("prev","Poprzednia",page>0)+button("next","Następna",more)+'</div>';
}
function loadServices(page=servicePageIndex){
  if(!remotePC.online||servicesBusy)return;
  servicesBusy=true;serviceError="";
  sendPC("serverServices",{page});
  if(screen==="services")render();
}
function parentFolder(){return folderPath.slice(0,folderPath.lastIndexOf("/"))||"/"}
function loadFolders(path=folderPath,page=folderPageIndex){
  if(path!==folderPath||page!==folderPageIndex){folderResult=null;folderError=""}
  folderPath=path;folderPageIndex=page;
  if(remotePC.online&&remotePC.features>=8){
    folderBusy=true;folderError="";
    sendPC("serverFolders",{path,page});
  }
  if(screen==="folders")render();
}
function folderPage(){
  const message=!remotePC.online?"Serwer jest offline.":remotePC.features<8?"Zaktualizuj agenta RemotePC na serwerze.":
    folderError||(folderBusy?"Odczyt katalogu…":folderResult?.folders.length?"":"Brak podkatalogów.");
  const rows=(folderResult?.folders||[]).map((name,i)=>onlineButton("folder-open-"+i,
    icon("files",18)+"<span class=\"grow\">"+escapeHtml(name)+"</span>"+icon("more",15),"item device-choice")).join("");
  return header("Foldery systemowe","Podgląd katalogów serwera.","Serwer")+
    '<div class="frame"><code class="server-path">'+escapeHtml(folderPath)+'</code></div>'+
    '<div class="actions">'+action("folder-up","Katalog wyżej","compact",folderPath==="/"?"disabled":"")+
    action("folder-refresh","Odśwież","compact",remotePC.online&&!folderBusy&&remotePC.features>=8?"":"disabled")+'</div>'+
    (message?'<p class="empty" role="status">'+escapeHtml(message)+'</p>':"")+
    '<div class="list">'+rows+'</div>'+serverPages("folders",folderPageIndex,folderResult?.more,folderBusy);
}
function sshPanel(){
  const saved=read("ssh."+remotePC.id,{});
  const user=saved.user||serverData?.sshUser||"";
  const port=saved.port||serverData?.sshPort||22;
  sheet("Połączenie SSH",escapeHtml(remotePC.address||remotePC.name)+" · Otwiera terminal w kliencie SSH na Androidzie.",
    '<label for="sshUser">Użytkownik</label><input id="sshUser" class="textinput" maxlength="63" autocapitalize="none" spellcheck="false" value="'+escapeHtml(user)+'">'+
    '<label for="sshPort">Port SSH</label><input id="sshPort" class="textinput" type="number" min="1" max="65535" value="'+port+'">'+
    primary("ssh-open","Otwórz klienta SSH","terminal")+action("ssh-copy","Skopiuj polecenie","secondary"));
}
function handleServerAction(actionName){
  if(actionName==="ssh"){sshPanel();return true}
  if(actionName==="ssh-open"||actionName==="ssh-copy"){
    const user=$("#sshUser")?.value.trim(), port=Number($("#sshPort")?.value);
    if(!/^[A-Za-z0-9_][A-Za-z0-9_.-]{0,62}$/.test(user||"")||!Number.isInteger(port)||port<1||port>65535){
      toast("Sprawdź nazwę użytkownika i port SSH.");return true;
    }
    save("ssh."+remotePC.id,{user,port});
    Phone.openSsh?.(user,port,actionName==="ssh-copy");
    return true;
  }
  if(actionName==="server-refresh"){loadServices();return true}
  if(actionName==="services-prev"||actionName==="services-next"){
    loadServices(servicePageIndex+(actionName==="services-prev"?-1:1));return true;
  }
  if(actionName==="folder-up"){loadFolders(parentFolder(),0);return true}
  if(actionName==="folder-refresh"){loadFolders();return true}
  if(actionName==="folders-prev"||actionName==="folders-next"){
    loadFolders(folderPath,folderPageIndex+(actionName==="folders-prev"?-1:1));return true;
  }
  if(actionName.startsWith("folder-open-")){
    const name=folderResult?.folders[Number(actionName.slice(12))];
    if(name)loadFolders((folderPath==="/"?"":folderPath)+"/"+name,0);
    return true;
  }
  if(actionName==="service-confirm"){
    const pending=pendingService;
    closeSheet();
    pendingService=null;
    if(pending&&pending.device===remotePC.id)sendPC("serverControl",pending.request);
    return true;
  }
  const parsed=/^service-(logs|start|stop|restart)-(\d+)$/.exec(actionName);
  if(!parsed)return false;
  const service=serverServices?.[Number(parsed[2])];
  if(!service)return true;
  const command=parsed[1];
  if(command==="logs"){sendPC("serverLogs",{unit:service.unit,scope:service.scope});return true}
  pendingService={device:remotePC.id,request:{unit:service.unit,scope:service.scope,action:command}};
  const label={start:"Uruchom",stop:"Zatrzymaj",restart:"Uruchom ponownie"}[command];
  sheet(label+" usługę?",escapeHtml(service.unit)+" · "+escapeHtml(remotePC.name),
    primary("service-confirm",label)+action("close","Anuluj","secondary"));
  return true;
}

function liveMenu(){devicePicker();}
function liveDispatch(a){
  if(a==="check-update"){nativeCall("checkUpdate");return true}
  if(a==="github-access"){nativeCall("githubAccess");return true}
  if(a==="pair"){
    if(pairBusy||code.length!==16)return true;
    if(!window.Phone?.pair){toast("Parowanie jest dostępne w APK.");return true}
    pairBusy=true;pairMessage="Szukanie urządzenia…";render();
    if(Phone.pairDevice)Phone.pairDevice(code,pairHint,pairRole);else Phone.pair(code,pairHint);
    return true;
  }
  if(a==="setup-pc"){pairMessage="";pairRole="pc";code="";pairHint="";go("pair");return true}
  if(a.startsWith("use-device-")){closeSheet();Phone.selectDevice?.(a.slice(11));return true}
  if(a==="device"&&remotePC.devices?.length){devicePicker();return true}
  if(!remotePC.paired)return false;
  if(a==="device"){liveMenu();return true}
  if(a==="device-info"){showDevice();return true}
  if(isServer()&&handleServerAction(a))return true;
  if(a==="clip-tile"){Phone.addClipboardTile();return true}
  if(a==="clip-background"){Phone.setBackgroundClipboard(!remotePC.background);return true}
  if(a.startsWith("device-tab-")){
    deviceTab=a.slice("device-tab-".length);
    sheet(escapeHtml(remotePC.name),isServer()?"Specyfikacja serwera":"Specyfikacja komputera",devicePanel());
    return true;
  }
  if(a==="wake-pc"){Phone.wake();return true}
  if(a==="cancel-transfer"){Phone.cancelFile();return true}
  if(a==="clear-folder"){Phone.clearFolder();return true}
  if(a.startsWith("tasktab-")){taskTab=a.slice(8);taskSearch="";render();return true}
  if(a.startsWith("entry-")){
    const app=taskData.apps[Number(a.slice(6))];
    if(app)sendPC("launchEntry",{id:app.id});
    return true;
  }
  if(a.startsWith("kill-confirm-")){
    const [pid,start]=a.slice("kill-confirm-".length).split("-").map(Number);
    closeSheet();sendPC("terminate",{pid,start,force:true});return true;
  }
  if(a.startsWith("terminate-confirm-")){
    const [pid,start]=a.slice(18).split("-").map(Number);
    closeSheet();sendPC("terminate",{pid,start});return true;
  }
  if(a.startsWith("terminate-")){
    const proc=taskData.processes.find(p=>p.pid===Number(a.slice(10)));
    if(proc?.stoppable)sheet("Zakończyć "+escapeHtml(proc.name)+"?","PID "+proc.pid+" · Niezapisane zmiany mogą zostać utracone.",
      primary("terminate-confirm-"+proc.pid+"-"+proc.start,"Zakończ proces","x")+(remotePC.features>=4?action("kill-confirm-"+proc.pid+"-"+proc.start,"Wymuś zakończenie","secondary"):"")+action("close","Anuluj","secondary"));
    return true;
  }
  if(a==="unpair"){sheet("Usunąć urządzenie?","Kolejne połączenie będzie wymagało nowego kodu parowania.",primary("unpair-yes","Usuń urządzenie","x")+action("close","Anuluj","secondary"));return true}
  if(a==="unpair-yes"){Phone.forget();closeSheet();go((remotePC.devices||[]).length>1?"home":"pair");return true}
  if(a==="refresh-apps"){refreshTasks();return true}
  if(a==="catalog"){sheet("Otwórz aplikację","Wybierz program z komputera.",remotePC.apps.map(app=>action("openapp-"+app.id,escapeHtml(app.name),"secondary",app.running?"disabled":"")).join("")||'Brak aplikacji w katalogu.');return true}
  if(a.startsWith("openapp-")){closeSheet();sendPC("launch",{id:a.slice(8)});return true}
  if(a.startsWith("endapp-")){const id=a.slice(7);const app=remotePC.apps.find(x=>x.id===id);if(app)sheet("Zamknąć "+escapeHtml(app.name)+"?","Niezapisane zmiany w programie mogą zostać utracone.",primary("stopapp-"+id,"Zamknij program","x")+action("close","Anuluj","secondary"));return true}
  if(a.startsWith("stopapp-")){closeSheet();sendPC("stop",{id:a.slice(8)});return true}
  if(a.startsWith("power-")){const key=a.slice(6);if(!remotePC.online){toast("Komputer jest offline.");return true}
    sheet(powerLabels[key]+" komputer?","Polecenie dotyczy komputera "+escapeHtml(remotePC.name)+".",primary("realpower-"+key,"Potwierdź",key)+action("close","Anuluj","secondary"));return true}
  if(a.startsWith("realpower-")){closeSheet();sendPC("power",{mode:a.slice(10)});return true}
  if(a==="left"||a==="right"){sendPC("click",{button:a});return true}
  if(a==="paste-pc"){sendPC("paste",{text:typed});return true}
  if(a==="samples"){sendPC("files");return true}
  if(a==="pick"&&!remotePC.online){toast("Komputer jest offline.");return true}
  if(a.startsWith("getfile-")){const name=remotePC.files[Number(a.slice(8))];closeSheet();if(name&&remotePC.online)Phone.receive(name);return true}
  if(a==="sync"){Phone.sync(!remotePC.sync);return true}
  if(a==="clip-get"){sendPC("clipGet");return true}
  if(a==="clip-send"){sendPC("clipSet",{text:clipText});return true}
  if(a==="own-clip"){Phone.ownClipboard();return true}
  return false;
}
window.rpcEvent=function(kind,data){
  if(kind!=="state"&&data.deviceId!==undefined&&data.deviceId!==remotePC.id)return;
  if(kind==="state"){
    const deviceChanged=data.id!==undefined&&(remotePC.id!==data.id||remotePC.role!==data.role);
    const changed=deviceChanged||["paired","online","sync","name","address","features","limit","wake","waking","background"].some(k=>remotePC[k]!==data[k]);
    Object.assign(remotePC,data);
    if(deviceChanged){
      closeSheet();
      inventory=null;serverData=null;serverServices=null;pendingService=null;remotePC.apps=[];remotePC.files=[];
      servicePageIndex=0;servicesMore=false;servicesBusy=false;serviceError="";
      folderPath="/";folderPageIndex=0;folderResult=null;folderError="";folderBusy=false;
      clearTimeout(motionTimer);motionTimer=0;moveX=moveY=0;
      taskData={processes:[],apps:[],total:0};taskReady=false;history=[];transferView=null;
      if(!["pair","perms","home"].includes(screen)){screen="home";window.scrollTo(0,0)}
    }
    if(!data.paired){inventory=null;remotePC.apps=[];taskData={processes:[],apps:[],total:0};taskReady=false}
    if(!data.online){servicesBusy=false;folderBusy=false}
    if(changed){
      if(data.paired&&screen==="pair"&&!pairBusy){go(read("ready",false)?"home":"perms")}
      else render();
      if(data.paired&&data.online&&screen==="tasks")refreshTasks();
      if(isServer()&&data.online&&screen==="home")sendPC("serverMetrics");
      if(isServer()&&data.online&&screen==="services")loadServices();
      if(isServer()&&data.online&&screen==="folders")loadFolders();
    }
  }else if(kind==="paired"){
    pairBusy=false;code="";pairMessage="";go(read("ready",false)?"home":"perms");nativeCall("refreshPermissions");
  }else if(kind==="pairError"){pairBusy=false;pairMessage=data.message||"Nie udało się połączyć.";render()}
  else if(kind==="notice")toast(data.message);
  else if(kind==="error")toast(data.message||"PC nie wykonał polecenia.");
  else if(kind==="apps"){remotePC.apps=(data.apps||[]).filter(a=>/^[a-z0-9]+$/.test(a.id));if(screen==="tasks")render()}
  else if(kind==="serverMetrics"&&isServer()){serverData=data;const view=$("#server-summary");if(view)view.innerHTML=serverSummary()}
  else if(kind==="serverServices"&&isServer()){
    serverServices=data.services||[];servicesBusy=false;servicePageIndex=data.page||0;servicesMore=Boolean(data.more);
    serviceError=(data.warnings||[]).map(scope=>scope==="user"?"Nie udało się odczytać usług użytkownika.":"Nie udało się odczytać usług systemowych.").join(" ");
    if(screen==="services")render();
  }
  else if(kind==="serverFolders"&&isServer()&&data.path===folderPath){
    folderResult=data;folderPageIndex=data.page;folderBusy=false;folderError="";
    if(screen==="folders")render();
  }
  else if(kind==="serverError"&&isServer()){
    if(data.op==="serverServices"){servicesBusy=false;serviceError=data.message||"Nie udało się pobrać usług."}
    if(data.op==="serverFolders"&&data.path===folderPath&&data.page===folderPageIndex){
      folderBusy=false;folderError=data.message||"Nie udało się otworzyć katalogu.";
    }
    if(screen==="services"||screen==="folders")render();
  }
  else if(kind==="serverLogs"&&isServer()){sheet(escapeHtml(data.unit),"Ostatnie wpisy w dzienniku systemd.",'<pre class="server-log">'+escapeHtml(data.logs)+'</pre>')}
  else if(kind==="serverControl"){toast("Operacja wykonana.");if(isServer()&&screen==="services")loadServices()}
  else if(kind==="deviceInfo"){inventory=compactInventory(data);getDeviceDetails()}
  else if(kind==="tasks"){taskData=data;taskReady=true;if(screen==="tasks")redrawTasks()}
  else if(kind==="wakeSent")toast("Wysłano sygnał Wake-on-LAN. Czekam na komputer.")
  else if(kind==="files"){
    remotePC.files=data.names||[];
    if(screen==="files")sheet("Pliki komputera",data.folder?"Udostępniony folder: "+escapeHtml(data.folder):"Folder RemotePC na komputerze.",
      remotePC.files.map((name,i)=>action("getfile-"+i,icon("document",17)+escapeHtml(name),"secondary")).join("")||"Folder jest pusty.");
  }else if(kind==="fileStart"){transferView={name:data.name,bytes:0,total:0};if(screen==="files")render()}
  else if(kind==="fileProgress"&&transferView){
    Object.assign(transferView,data);
    const target=$("#activeTransfer");
    if(target)target.innerHTML=transferPanel();
  }else if(kind==="fileEnd"){transferView=null;if(screen==="files")render();if(data.cancelled)toast("Anulowano transfer.");}
  else if(kind==="fileDone"){history.unshift({ic:data.dir==="send"?"upload":"download",name:data.name,note:data.dir==="send"?"Telefon → PC":"PC → telefon"});history=history.slice(0,30);render();toast("Transfer zakończony")}
  else if(["launch","stop","terminate","launchEntry"].includes(kind)){toast("Polecenie przyjęte.");setTimeout(()=>{if(remotePC.online&&screen==="tasks")refreshTasks()},650)}
  else if(kind==="localClip"){clipText=data.text;render()}
  else if(kind==="clipGet")toast("Zapisano tekst w schowku telefonu.");
  else if(kind==="clipSet")toast("Zaktualizowano schowek PC.");
  else if(kind==="paste")toast("Wysłano tekst do aktywnego okna.");
  else if(kind==="power")toast("PC przyjął polecenie zasilania.");
};

document.addEventListener("input",event=>{
  if(event.target.id==="taskSearch"){taskSearch=event.target.value;redrawTasks()}
});
document.addEventListener("change",event=>{
  if(event.target.id==="taskSort"){taskSort=event.target.value;redrawTasks()}
});
setInterval(()=>{if(screen==="tasks"&&remotePC.features>=3&&remotePC.online&&document.visibilityState==="visible")refreshTasks()},3500);

setInterval(()=>{if(isServer()&&remotePC.online&&document.visibilityState==="visible"&&screen==="home")sendPC("serverMetrics")},6500);
