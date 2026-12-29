(function () {
  if (window.__vayuMdLoaded) return;
  window.__vayuMdLoaded = true;

  var STYLE_ID = "vayu-md-style";
  if (typeof document !== "undefined" && !document.getElementById(STYLE_ID)) {
    var st = document.createElement("style");
    st.id = STYLE_ID;
    st.textContent = [
      ".vayu-md{font-size:13px;line-height:1.5;color:var(--text,#ececec);overflow-wrap:anywhere;word-break:break-word;min-width:0;max-width:100%}",
      ".vayu-md>*:first-child{margin-top:0}.vayu-md>*:last-child{margin-bottom:0}",
      ".vayu-md p{margin:0 0 8px}",
      ".vayu-md h1,.vayu-md h2,.vayu-md h3,.vayu-md h4,.vayu-md h5,.vayu-md h6{margin:12px 0 6px;font-weight:700;line-height:1.25;color:var(--white,#fff)}",
      ".vayu-md h1{font-size:17px}.vayu-md h2{font-size:15px}.vayu-md h3{font-size:14px}.vayu-md h4,.vayu-md h5,.vayu-md h6{font-size:13px;color:var(--muted,#9a9a9a)}",
      ".vayu-md hr{border:0;border-top:1px solid var(--border,#2e2e2e);margin:10px 0}",
      ".vayu-md blockquote{margin:6px 0;padding:4px 10px;border-left:3px solid var(--accent,#7ab7ff);color:var(--muted,#9a9a9a);background:rgba(255,255,255,.02);border-radius:0 6px 6px 0}",
      ".vayu-md ul,.vayu-md ol{margin:4px 0 8px;padding-left:20px}.vayu-md li{margin:2px 0}",
      ".vayu-md code{font:12px/1.4 ui-monospace,SFMono-Regular,Menlo,monospace;background:var(--surface-alt,#262626);border:1px solid var(--border,#2e2e2e);border-radius:5px;padding:1px 5px}",
      ".vayu-md a{color:var(--accent,#7ab7ff);text-decoration:underline;text-underline-offset:2px}",
      ".vayu-md-code{margin:8px 0;border:1px solid var(--border,#2e2e2e);border-radius:10px;background:var(--bg,#151515);overflow:hidden;max-width:100%}",
      ".vayu-md-code-hdr{display:flex;align-items:center;justify-content:space-between;gap:8px;padding:5px 10px;background:var(--surface,#1f1f1f);border-bottom:1px solid var(--border,#2e2e2e);font-size:11px;color:var(--muted,#9a9a9a)}",
      ".vayu-md-copy{border:1px solid var(--border,#2e2e2e);background:var(--surface-alt,#262626);color:var(--text,#ececec);border-radius:999px;padding:2px 9px;font-size:10.5px;font-weight:600;cursor:pointer}",
      ".vayu-md-code pre{margin:0;padding:10px;overflow-x:auto;font:12px/1.45 ui-monospace,SFMono-Regular,Menlo,monospace;white-space:pre;max-height:320px}",
      ".vayu-md-table-wrap{margin:8px 0;overflow-x:auto;max-width:100%;border:1px solid var(--border,#2e2e2e);border-radius:10px}",
      ".vayu-md table{border-collapse:collapse;width:100%;font-size:12px}",
      ".vayu-md th,.vayu-md td{border-bottom:1px solid var(--border,#2e2e2e);border-right:1px solid var(--border,#2e2e2e);padding:6px 9px;text-align:left;vertical-align:top}",
      ".vayu-md th:last-child,.vayu-md td:last-child{border-right:0}",
      ".vayu-md tr:last-child td{border-bottom:0}",
      ".vayu-md th{background:var(--surface-alt,#262626);color:var(--white,#fff);font-weight:700}"
    ].join("");
    document.head.appendChild(st);
  }

  function esc(s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;", "'": "&#39;" }[c];
    });
  }

  function safeUrl(raw) {
    var u = String(raw || "").trim();
    if (/^(https?:\/\/|mailto:)/i.test(u)) return u;
    return "";
  }

  function renderInline(raw) {
    var codes = [];
    var text = String(raw || "").replace(/`([^`\n]+)`/g, function (_, code) {
      var idx = codes.length;
      codes.push("<code>" + esc(code) + "</code>");
      return "\u0000C" + idx + "\u0000";
    });
    text = esc(text);
    // Links: only allow http://, https://, and mailto: after HTML escaping.
    text = text.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, function (_, label, url) {
      var decoded = url.replace(/&amp;/g, "&").replace(/&quot;/g, "\"");
      var safe = safeUrl(decoded);
      if (!safe) return label + " (" + url + ")";
      return '<a href="' + esc(safe) + '" target="_blank" rel="noopener noreferrer">' + label + "</a>";
    });
    text = text.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
    text = text.replace(/__([^_]+)__/g, "<strong>$1</strong>");
    text = text.replace(/(^|[^\*])\*([^\*\n]+)\*/g, "$1<em>$2</em>");
    text = text.replace(/(^|[^_])_([^_\n]+)_/g, "$1<em>$2</em>");
    text = text.replace(/\u0000C(\d+)\u0000/g, function (_, i) {
      return codes[Number(i)] || "";
    });
    return text;
  }

  function splitTableRow(line) {
    var t = line.trim();
    if (t.charAt(0) === "|") t = t.slice(1);
    if (t.charAt(t.length - 1) === "|") t = t.slice(0, -1);
    return t.split("|").map(function (c) { return c.trim(); });
  }

  function isTableSep(line) {
    var t = line.trim();
    if (t.indexOf("|") === -1) return false;
    var cells = splitTableRow(t);
    return cells.length > 0 && cells.every(function (c) { return /^:?-{2,}:?$/.test(c); });
  }

  function renderMarkdown(md) {
    var src = String(md == null ? "" : md).replace(/\r\n/g, "\n");
    if (!src.trim()) return "";
    var lines = src.split("\n");
    var out = [];
    var i = 0;

    while (i < lines.length) {
      var line = lines[i];
      var trim = line.trim();

      if (!trim) { i++; continue; }

      // Fenced code blocks.
      var fence = trim.match(/^(`{3,})\s*([^\s`]*)/);
      if (fence) {
        var mark = fence[1];
        var lang = fence[2] || "code";
        var code = [];
        i++;
        while (i < lines.length && lines[i].trim().indexOf(mark) !== 0) {
          code.push(lines[i]);
          i++;
        }
        if (i < lines.length) i++;
        var body = code.join("\n");
        out.push(
          '<div class="vayu-md-code">' +
            '<div class="vayu-md-code-hdr"><span>' + esc(lang) + '</span>' +
            '<button type="button" class="vayu-md-copy">Copy</button></div>' +
            "<pre>" + esc(body) + "</pre>" +
          "</div>"
        );
        continue;
      }

      // Headings.
      var hm = trim.match(/^(#{1,6})\s+(.*)$/);
      if (hm) {
        var lvl = hm[1].length;
        out.push("<h" + lvl + ">" + renderInline(hm[2]) + "</h" + lvl + ">");
        i++;
        continue;
      }

      // Horizontal rules.
      if (/^(---|\*\*\*|___)$/.test(trim)) {
        out.push("<hr>");
        i++;
        continue;
      }

      // Pipe tables.
      if (trim.indexOf("|") !== -1 && i + 1 < lines.length && isTableSep(lines[i + 1])) {
        var head = splitTableRow(trim);
        i += 2;
        var rows = [];
        while (i < lines.length && lines[i].trim().indexOf("|") !== -1 && lines[i].trim() !== "") {
          rows.push(splitTableRow(lines[i]));
          i++;
        }
        var th = head.map(function (c) { return "<th>" + renderInline(c) + "</th>"; }).join("");
        var tb = rows.map(function (r) {
          return "<tr>" + head.map(function (_, idx) { return "<td>" + renderInline(r[idx] || "") + "</td>"; }).join("") + "</tr>";
        }).join("");
        out.push('<div class="vayu-md-table-wrap"><table><thead><tr>' + th + "</tr></thead><tbody>" + tb + "</tbody></table></div>");
        continue;
      }

      // Blockquotes.
      if (trim.charAt(0) === ">") {
        var q = [];
        while (i < lines.length && lines[i].trim().charAt(0) === ">") {
          q.push(lines[i].trim().replace(/^>\s?/, ""));
          i++;
        }
        out.push("<blockquote>" + renderInline(q.join(" ")) + "</blockquote>");
        continue;
      }

      // Unordered lists.
      if (/^[-*]\s+/.test(trim)) {
        var items = [];
        while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
          items.push("<li>" + renderInline(lines[i].trim().replace(/^[-*]\s+/, "")) + "</li>");
          i++;
        }
        out.push("<ul>" + items.join("") + "</ul>");
        continue;
      }

      // Ordered lists.
      if (/^\d+\.\s+/.test(trim)) {
        var oitems = [];
        while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
          oitems.push("<li>" + renderInline(lines[i].trim().replace(/^\d+\.\s+/, "")) + "</li>");
          i++;
        }
        out.push("<ol>" + oitems.join("") + "</ol>");
        continue;
      }

      // Paragraphs.
      var para = [];
      while (i < lines.length) {
        var lt = lines[i].trim();
        if (!lt || /^(`{3,}|#{1,6}\s|>\s?|[-*]\s+|\d+\.\s+|---|\*\*\*|___)/.test(lt)) break;
        if (lt.indexOf("|") !== -1 && i + 1 < lines.length && isTableSep(lines[i + 1])) break;
        para.push(renderInline(lt));
        i++;
      }
      if (para.length) out.push("<p>" + para.join("<br>") + "</p>");
    }
    return '<div class="vayu-md">' + out.join("") + "</div>";
  }

  function bindMarkdownCopy(root) {
    if (!root || root.__vayuMdBound) return;
    root.__vayuMdBound = true;
    root.addEventListener("click", function (ev) {
      var btn = ev.target && ev.target.closest ? ev.target.closest(".vayu-md-copy") : null;
      if (!btn || !root.contains(btn)) return;
      var box = btn.closest(".vayu-md-code");
      var pre = box ? box.querySelector("pre") : null;
      if (!pre || !navigator.clipboard) return;
      navigator.clipboard.writeText(pre.textContent || "").then(function () {
        var old = btn.textContent;
        btn.textContent = "Copied";
        setTimeout(function () { btn.textContent = old; }, 1400);
      }).catch(function () {});
    });
  }

  if (typeof window !== "undefined") {
    window.vayu = window.vayu || {};
    window.vayu.renderMarkdown = renderMarkdown;
    window.vayu.bindMarkdownCopy = bindMarkdownCopy;
    window.vayu.mdEsc = esc;
  }
})();
