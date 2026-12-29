// SPDX-License-Identifier: MIT
import { el, button, scope, copy } from "./ui.js";
export function mountPlacements(ctx, host, data) {
  const root = el("section", "placements-view"), life = scope(root);
  const toolbar = el("div", "placements-tools"), search = el("input"), readout = el("span", "mono");
  search.placeholder = "Search archetypes"; search.setAttribute("aria-label", "Search placements");
  const canvas = el("canvas", "placements-map"); canvas.setAttribute("aria-label", "Top-down entity placements"); canvas.tabIndex = 0;
  const scroll = el("div", "placements-table-scroll pane-scroll"), table = el("table", "placements-table"), head = el("thead"), headings = el("tr"), tbody = el("tbody");
  for (const h of ["Archetype", "X, Y, Z", "Scale", "LOD", "Action"]) headings.append(el("th", "", h));
  head.append(headings); table.append(head, tbody); scroll.append(table);
  const entities = data.entities || [], min = data.boundsMin || [0,0,0], max = data.boundsMax || [1,1,1];
  let selected = null, zoom = 1, pan = [0,0], drag = null, points = [], rows = new Map();
  const reset = () => { zoom = 1; pan = [0,0]; draw(); };
  toolbar.append(search, button("Frame map", reset), readout);
  root.append(toolbar, canvas, scroll); host.append(root);
  function filtered() { return entities.filter(e => e.archetype.toLowerCase().includes(search.value.toLowerCase())); }
  function select(entity, reveal = false) {
    selected = entity.index;
    for (const [index,row] of rows) { row.classList.toggle("selected", index === selected); row.setAttribute("aria-selected", String(index === selected)); }
    if (reveal) rows.get(selected)?.scrollIntoView({block:"nearest"});
    root.dataset.selected = String(selected); draw();
  }
  function fill() {
    tbody.replaceChildren(); rows = new Map();
    for (const e of filtered()) {
      const row = el("tr"); row.tabIndex = 0;
      row.append(el("td", "", e.archetype), el("td", "mono", e.position.map(n => n.toFixed(2)).join(", ")), el("td", "mono", e.scale.join(" / ")), el("td", "mono", e.lodDist));
      const action = el("td"); action.append(button("Copy Coords", event => { event.stopPropagation(); ctx.run(async () => { await copy(e.position.join(", ")); ctx.toast("Coordinates copied"); }); })); row.append(action);
      row.onclick = () => select(e); row.onkeydown = ev => { if (ev.key === "Enter") select(e); };
      rows.set(e.index,row); tbody.append(row);
    }
    draw();
  }
  function draw() {
    if (!life.alive || !canvas.clientWidth || !canvas.clientHeight) return;
    const w = canvas.clientWidth, h = canvas.clientHeight, dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(w*dpr); canvas.height = Math.round(h*dpr);
    const g = canvas.getContext("2d"); g.scale(dpr,dpr); g.fillStyle = "#100f18"; g.fillRect(0,0,w,h);
    const scale = Math.min((w-50)/Math.max(1,max[0]-min[0]),(h-40)/Math.max(1,max[1]-min[1]))*zoom;
    const project = p => [w/2+pan[0]+(p[0]-(min[0]+max[0])/2)*scale,h/2+pan[1]-(p[1]-(min[1]+max[1])/2)*scale];
    const a=project(min), b=project(max), origin=project([0,0]);
    g.strokeStyle="#383042"; g.strokeRect(a[0],b[1],b[0]-a[0],a[1]-b[1]);
    g.strokeStyle="#36505a"; g.beginPath(); g.moveTo(0,origin[1]);g.lineTo(w,origin[1]);g.moveTo(origin[0],0);g.lineTo(origin[0],h);g.stroke();
    g.fillStyle="#9990a8";g.font="11px monospace";g.fillText("X +",w-40,Math.max(15,Math.min(h-8,origin[1]-6)));g.fillText("Y +",Math.max(8,Math.min(w-40,origin[0]+6)),16);
    points=filtered().map(e=>({e,p:project(e.position)}));
    for (const {e,p} of points) { g.beginPath();g.arc(...p,e.index===selected?6:3.5,0,Math.PI*2);g.fillStyle=e.index===selected?"#ff69a7":"#86c8d1";g.fill(); if(e.index===selected){g.strokeStyle="#ffb7d5";g.stroke();} }
    readout.textContent=`${points.length} / ${data.total ?? entities.length} entities | X ${min[0].toFixed(1)} to ${max[0].toFixed(1)} | Y ${min[1].toFixed(1)} to ${max[1].toFixed(1)} | ${zoom.toFixed(1)}x`;
    root.dataset.zoom=String(zoom);
  }
  life.on(search,"input",fill);
  life.on(canvas,"pointerdown",e=>{drag={x:e.clientX,y:e.clientY,moved:0};canvas.setPointerCapture(e.pointerId);});
  life.on(canvas,"pointermove",e=>{if(!drag)return;const dx=e.clientX-drag.x,dy=e.clientY-drag.y;drag.moved+=Math.abs(dx)+Math.abs(dy);drag.x=e.clientX;drag.y=e.clientY;pan[0]+=dx;pan[1]+=dy;draw();});
  life.on(canvas,"pointerup",e=>{if(drag&&drag.moved<5){const r=canvas.getBoundingClientRect(),x=e.clientX-r.left,y=e.clientY-r.top;const nearest=points.map(p=>({...p,d:Math.hypot(p.p[0]-x,p.p[1]-y)})).sort((a,b)=>a.d-b.d)[0];if(nearest?.d<12)select(nearest.e,true);}drag=null;});
  life.on(canvas,"pointercancel",()=>drag=null);
  life.on(canvas,"wheel",e=>{e.preventDefault(); const old=zoom;zoom=Math.max(.2,Math.min(50,zoom*Math.exp(-e.deltaY*.001)));const r=canvas.getBoundingClientRect(); const x=e.clientX-r.left-r.width/2,y=e.clientY-r.top-r.height/2;pan=[x-(x-pan[0])*zoom/old,y-(y-pan[1])*zoom/old];draw();},{passive:false});
  const observer=new ResizeObserver(draw);observer.observe(canvas);life.add(()=>observer.disconnect());
  fill(); return life;
}
