function rgb(hex) {
  return hex.slice(1).match(/../g).map(c=>parseInt(c,16));
}

function mix(a,b,t) {
  const end = rgb(b);
  return rgb(a).map((v,i)=>Math.round(v+(end[i]-v)*t));
}

export function palette(tokens) {
  const {surface,ok,accent,text} = tokens;
  return [mix(surface.hex,surface.hex,0),
    ...[.52,.68,.85,1].map(t=>mix(surface.hex,ok.hex,t)),
    ...[.55,.72,.92,1].map(t=>mix(surface.hex,accent.hex,t)),
    ...[.32,.66,1].map(t=>mix(accent.hex,text.hex,t))];
}

export function ansi(rows,colors,symbols) {
  const bg = "\x1b[48;2;"+colors[0].join(";")+"m";
  const lines = rows.map(row=>{
    let last = -1;
    return bg+row.map(level=>{
      const ink = last===level?"":"\x1b[38;2;"+colors[level].join(";")+"m";
      last = level;
      return ink+symbols[level];
    }).join("")+"\x1b[0m\n";
  });
  return lines.join("");
}

export function designArgs({theme,contrast,motion}) {
  return ["--json",theme,contrast,motion,"en","control","21","false","auto","700","90","75"];
}

export function levels({cells,curves},time) {
  return cells.map(row=>row.map(code=>curves[code][time]));
}
