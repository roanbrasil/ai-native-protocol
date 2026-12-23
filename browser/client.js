// Browser-only loopback example. A binding carries data and grants no authority.
export async function openSession(url, pin, Transport = globalThis.WebTransport) {
    if (!globalThis.isSecureContext || typeof Transport !== "function")
        throw new Error("unsupported_transport");
    const session = new Transport(url, {
        serverCertificateHashes: [{algorithm: "sha-256", value: new Uint8Array(pin)}]
    });
    await session.ready;
    return session;
}

export async function exchange(session, text) {
    const bytes = new TextEncoder().encode(text);
    if (bytes.length > 65536) throw new Error("record_too_large");
    const stream = await session.createBidirectionalStream();
    const writer = stream.writable.getWriter();
    await writer.write(bytes);
    await writer.close();
    const reader = stream.readable.getReader();
    const buffer = new Uint8Array(65536);
    let size = 0;
    for (;;) {
        const {value, done} = await reader.read();
        if (done) break;
        if (size + value.length > buffer.length) {
            await reader.cancel();
            throw new Error("response_too_large");
        }
        buffer.set(value, size);
        size += value.length;
    }
    const reply = new TextDecoder("utf-8", {fatal: true}).decode(buffer.subarray(0, size));
    if (reply.startsWith("error:")) throw new Error(reply.slice(6));
    return JSON.parse(reply);
}

export function pack(cap, data) {
    const binding = "a2a@1.0";
    const requires = ["thread", "report-only", "aap.tally"];
    if (cap.parent !== "ai-native/0.1" || cap.profile !== "ayllu/aap/0.1" ||
        cap.operation !== "debate.decision" || !Array.isArray(cap.bindings) ||
        !cap.bindings.includes(binding) || !Array.isArray(cap.supports) ||
        !requires.every(k => cap.supports.includes(k)))
        throw new Error("incompatible");
    if (!Number.isSafeInteger(cap.max_bytes) || new TextEncoder().encode(JSON.stringify(data)).length > cap.max_bytes)
        throw new Error("payload_too_large");
    return JSON.stringify({data: {parent: cap.parent, profile: cap.profile,
        operation: cap.operation, binding, requires, thread: data.thread, data}});
}
