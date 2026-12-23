// Interactive network topology map. Uses vendored Leaflet.
(function () {
  const root = document.getElementById("netmap");
  const dataEl = document.getElementById("netmap-data");
  if (!root || !dataEl || !window.L) return;

  const data = JSON.parse(dataEl.textContent);
  const nodes = Object.fromEntries(data.node.map((n) => [n.id, n]));
  const info = document.getElementById("netmap-info");
  const defaultInfo = info ? info.innerHTML : "";

  const KINDS = {
    wireguard: { label: "WireGuard tunnel", color: "#2ba3e6" },
    internal: { label: "Internal network", color: "#54c27a" },
    dn42: { label: "DN42 peering", color: "#f0954a" },
  };

  const map = L.map(root, {
    scrollWheelZoom: false, // don't hijack page scrolling, see below
    zoomSnap: 0.25,
    attributionControl: true,
  });
  L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
    maxZoom: 12,
    minZoom: 3,
    className: "nm-tiles", // toned down in style.scss
    attribution:
      // OSM my beloved <3
      '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors',
  }).addTo(map);

  // Calc node pos (and maybe nudge)
  function pos(n) {
    const ll = L.latLng(n.lat, n.lng);
    if (!n.nudge) return ll;
    const z = map.getZoom();
    return map.unproject(
      map.project(ll, z).add(L.point(n.nudge[0], n.nudge[1])),
      z,
    );
  }

  // Scroll-zoom only once the map has been clicked into
  map.on("click focus", () => map.scrollWheelZoom.enable());
  root.addEventListener("mouseleave", () => map.scrollWheelZoom.disable());

  // Incomprehensible eased arc function I asked an LLM about
  function arc(a, b, bend) {
    if (!bend) return [a, b];
    const [la, lo] = a,
      [lb, lob] = b;
    const mx = (la + lb) / 2,
      my = (lo + lob) / 2;
    const dx = lb - la,
      dy = lob - lo;
    const cx = mx - dy * bend,
      cy = my + dx * bend;
    const pts = [];
    for (let i = 0; i <= 24; i++) {
      const t = i / 24,
        u = 1 - t;
      pts.push([
        u * u * la + 2 * u * t * cx + t * t * lb,
        u * u * lo + 2 * u * t * cy + t * t * lob,
      ]);
    }
    return pts;
  }

  function esc(s) {
    return String(s ?? "").replace(
      /[&<>"']/g,
      (c) =>
        ({
          "&": "&amp;",
          "<": "&lt;",
          ">": "&gt;",
          '"': "&quot;",
          "'": "&#39;",
        })[c],
    );
  }

  function show(html) {
    if (info) info.innerHTML = html;
  }

  const groups = {}; // layers
  for (const k of Object.keys(KINDS)) groups[k] = L.layerGroup().addTo(map);

  const lines = [];
  for (const l of data.link) {
    const a = nodes[l.from],
      b = nodes[l.to];
    if (!a || !b) continue;
    const kind = KINDS[l.kind];
    const bend =
      l.kind === "dn42" ? 0.2 : l.kind === "wireguard" && !l.over ? 0.1 : 0;
    const style =
      l.kind === "internal"
        ? { color: kind.color, weight: 12, opacity: 0.4, lineCap: "round" }
        : {
            color: kind.color,
            weight: 3.5,
            opacity: 0.9,
            dashArray: l.planned ? "7 7" : null,
          };
    const line = L.polyline([], style);
    // wide invisible twin so it's easier to hover/click
    const hit = L.polyline([], { color: "#000", opacity: 0, weight: 16 });

    const title = `${esc(a.name)} / ${esc(b.name)}`;
    const desc =
      `<strong class="nm-kind" style="--c:${kind.color}">${kind.label}${l.planned ? " (being set up)" : ""}</strong>` +
      `<h3>${title}</h3>` +
      (l.over ? `<p>Runs over ${esc(l.over)}, not the internet.</p>` : "") +
      (l.about ? `<p>${esc(l.about)}</p>` : "");

    hit.bindTooltip(`${kind.label}: ${title}`, {
      sticky: true,
      className: "nm-tip",
    });
    hit.on("mouseover", () =>
      line.setStyle({ weight: style.weight + 2.5, opacity: 1 }),
    );
    hit.on("mouseout", () => line.setStyle(style));
    hit.on("click", (e) => {
      L.DomEvent.stopPropagation(e);
      show(desc);
    });

    groups[l.kind].addLayer(line).addLayer(hit);
    lines.push({ l, line, hit, style, a, b, bend });
  }

  function linksOf(id) {
    return data.link.filter((l) => l.from === id || l.to === id);
  }

  function highlight(id) {
    for (const { l, line, style } of lines) {
      const mine = !id || l.from === id || l.to === id;
      line.setStyle({ opacity: mine ? (style.opacity ?? 1) : 0.12 });
    }
  }

  const markers = [];
  for (const n of data.node) {
    const icon = L.divIcon({
      className: `nm-node nm-${n.kind}${n.label === "left" ? " nm-left" : ""}`,
      html: `<span class="nm-dot"></span><span class="nm-label">${esc(n.name)}</span>`,
      iconSize: null,
      iconAnchor: [0, 0],
    });
    const m = L.marker([n.lat, n.lng], {
      icon,
      title: n.name,
      riseOnHover: true,
    }).addTo(map);
    markers.push({ n, m });

    const roles = { router: "Router", host: "Host", dn42: "Elsewhere" };
    const peers = linksOf(n.id)
      .map((l) => {
        const other = nodes[l.from === n.id ? l.to : l.from];
        return `<li><span class="nm-swatch" style="--c:${KINDS[l.kind].color}"></span>${esc(other.name)} <small>${KINDS[l.kind].label.toLowerCase()}</small></li>`;
      })
      .join("");
    const desc =
      `<strong class="nm-kind">${roles[n.kind]} &middot; ${esc(n.place)}</strong>` +
      `<h3>${esc(n.name)}</h3>` +
      `<p>${esc(n.about)}</p>` +
      (n.ipv4
        ? `<p class="nm-addr"><code>${esc(n.ipv4)}</code> <code>${esc(n.ipv6)}</code></p>`
        : "") +
      (peers ? `<ul class="nm-peers">${peers}</ul>` : "");

    m.on("mouseover focus", () => highlight(n.id));
    m.on("mouseout blur", () => highlight(null));
    m.on("click keypress", (e) => {
      if (e.originalEvent) L.DomEvent.stopPropagation(e.originalEvent);
      show(desc);
    });
  }

  function redraw() {
    for (const { n, m } of markers) m.setLatLng(pos(n));
    for (const { line, hit, a, b, bend } of lines) {
      const pa = pos(a),
        pb = pos(b);
      const pts = arc([pa.lat, pa.lng], [pb.lat, pb.lng], bend);
      line.setLatLngs(pts);
      hit.setLatLngs(pts);
    }
  }
  map.on("zoomend", redraw);

  map.on("click", () => show(defaultInfo));
  map.fitBounds(
    data.node.map((n) => [n.lat, n.lng]),
    { padding: [40, 40] },
  );
  redraw();

  // legend toggles
  document.querySelectorAll("[data-netmap-toggle]").forEach((btn) => {
    const k = btn.dataset.netmapToggle;
    btn.addEventListener("click", () => {
      const on = map.hasLayer(groups[k]);
      if (on) map.removeLayer(groups[k]);
      else map.addLayer(groups[k]);
      btn.setAttribute("aria-pressed", on ? "false" : "true");
    });
  });
})();
