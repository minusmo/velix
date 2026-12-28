"""A small language server for the tests. It speaks the real protocol over stdin and stdout.

* hover: "docs for <word under the cursor>"
* definition: every line of the open files with "fn <word>"
* references: every place where the word occurs in the open files
* completion: every word of the file that starts with what is typed before the cursor
* diagnostics: an error for every ERROR in a file, a warning for every WARN

So what it answers depends on the position and the text it was sent.
"""

import json
import re
import sys

files = {}


def read():
    length = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            sys.exit(0)
        if not line.strip():
            return json.loads(sys.stdin.buffer.read(length))
        name, value = line.decode().split(":", 1)
        if name.lower() == "content-length":
            length = int(value)


def write(message):
    body = json.dumps({"jsonrpc": "2.0", **message}).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def utf16(text):
    return len(text.encode("utf-16-le")) // 2


def range_at(line, number, start, end):
    return {
        "start": {"line": number, "character": utf16(line[:start])},
        "end": {"line": number, "character": utf16(line[:end])},
    }


def find(pattern):
    """All matches of the first group of `pattern` in the open files."""
    return [
        {"uri": uri, "range": range_at(line, number, *match.span(1))}
        for uri, text in files.items()
        for number, line in enumerate(text.split("\n"))
        for match in re.finditer(pattern, line)
    ]


def publish(uri):
    diagnostics = [
        {"range": place["range"], "severity": severity, "source": "mock", "message": f"found {word}"}
        for word, severity in [("ERROR", 1), ("WARN", 2)]
        for place in find(rf"\b({word})\b")
        if place["uri"] == uri
    ]
    diagnostics.sort(key=lambda d: d["range"]["start"]["line"])
    write({
        "method": "textDocument/publishDiagnostics",
        "params": {"uri": uri, "diagnostics": diagnostics},
    })


def answer(method, params):
    if method == "initialize":
        return {"capabilities": {}}
    if method == "shutdown":
        return None
    text = files[params["textDocument"]["uri"]]
    line = text.split("\n")[params["position"]["line"]]
    before = line.encode("utf-16-le")[: params["position"]["character"] * 2].decode("utf-16-le")
    prefix = re.search(r"\w*$", before)[0]
    word = prefix + re.match(r"\w*", line[len(before):])[0]
    if method == "textDocument/completion":
        words = sorted({w for w in re.findall(r"\w+", text) if w.startswith(prefix) and w != prefix})
        return [{"label": w, "detail": "word"} for w in words]
    if not word:
        return None
    if method == "textDocument/hover":
        return {"contents": {"kind": "markdown", "value": f"docs for {word}"}}
    if method == "textDocument/definition":
        return find(rf"\bfn ({word})\b")
    if method == "textDocument/references":
        return find(rf"\b({word})\b")
    raise ValueError(method)


while True:
    message = read()
    method, params = message.get("method"), message.get("params")
    if method == "exit":
        break
    if method == "textDocument/didOpen":
        files[params["textDocument"]["uri"]] = params["textDocument"]["text"]
        publish(params["textDocument"]["uri"])
    elif method == "textDocument/didChange":
        files[params["textDocument"]["uri"]] = params["contentChanges"][0]["text"]
        publish(params["textDocument"]["uri"])
    elif method == "textDocument/didClose":
        files.pop(params["textDocument"]["uri"], None)
    elif "id" in message and method:
        write({"id": message["id"], "result": answer(method, params)})
