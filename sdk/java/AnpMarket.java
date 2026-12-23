import com.fasterxml.jackson.databind.*;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.io.*;
import java.net.InetSocketAddress;
import java.security.MessageDigest;
import java.security.GeneralSecurityException;
import java.time.Instant;
import java.util.*;
import java.util.concurrent.*;
import javax.net.ssl.*;

/** One pinned provider. Supply a trusted mTLS context and a bounded I/O executor. */
public record AnpMarket(String name, String host, int port, String fingerprint,
                        SSLContext tls, Executor executor) {
    private static final String PROTOCOL = "ai-native/market/0.1";
    private static final ObjectMapper JSON = new ObjectMapper()
        .enable(DeserializationFeature.FAIL_ON_READING_DUP_TREE_KEY)
        .enable(DeserializationFeature.FAIL_ON_TRAILING_TOKENS);

    public record Quote(String id, String agent, String request, String capability,
                        long price, long durationMs, long expiresAt) {}
    public record Candidate(String agent, long price) {}
    public record Results(List<Candidate> matches, List<String> unavailable) {}

    private static String id(String value) {
        if (value == null || !value.matches("[a-zA-Z0-9_.:-]{1,128}"))
            throw new IllegalArgumentException("invalid identifier");
        return value;
    }

    private static long amount(long n) {
        if (n < 0 || n > 9007199254740991L) throw new IllegalArgumentException("invalid amount");
        return n;
    }

    private static long number(JsonNode n) {
        if (!n.isIntegralNumber() || !n.canConvertToLong()) throw new IllegalArgumentException("integer required");
        return amount(n.longValue());
    }

    private CompletableFuture<JsonNode> call(ObjectNode request) {
        return CompletableFuture.supplyAsync(() -> {
            try (var socket = (SSLSocket) tls.getSocketFactory().createSocket()) {
                var params = socket.getSSLParameters();
                params.setEndpointIdentificationAlgorithm("HTTPS");
                socket.setSSLParameters(params);
                socket.connect(new InetSocketAddress(host, port), 5000);
                socket.setSoTimeout(5000);
                socket.startHandshake();
                byte[] cert = socket.getSession().getPeerCertificates()[0].getEncoded();
                String pin = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(cert));
                if (!pin.equals(fingerprint)) throw new IOException("provider mismatch");
                byte[] data = JSON.writeValueAsBytes(JSON.createArrayNode().add(PROTOCOL).add(request));
                var out = new DataOutputStream(socket.getOutputStream());
                out.writeInt(data.length);
                out.write(data);
                out.flush();
                var in = new DataInputStream(socket.getInputStream());
                int size = in.readInt();
                if (size < 1 || size > 65536) throw new IOException("response size");
                byte[] body = new byte[size];
                in.readFully(body);
                JsonNode pair = JSON.readTree(body);
                if (pair == null || !pair.isArray() || pair.size()!=2 ||
                    !PROTOCOL.equals(pair.get(0).textValue()) || !pair.get(1).isObject() ||
                    pair.get(1).has("error")) throw new IOException("market request rejected");
                return pair.get(1);
            } catch (IOException | GeneralSecurityException e) {
                throw new CompletionException(e);
            }
        }, executor);
    }

    public static CompletableFuture<Results> find(List<AnpMarket> peers, String capability, long budget) {
        id(capability);
        amount(budget);
        if (peers.size()>64 || peers.stream().map(p -> id(p.name)).distinct().count()!=peers.size())
            throw new IllegalArgumentException("invalid peers");
        var polls = new TreeMap<String,CompletableFuture<Optional<Candidate>>>();
        for (var peer : peers) {
            polls.put(peer.name, peer.call(JSON.createObjectNode().put("op","list")).thenApply(doc -> {
                JsonNode prices = doc.path("prices");
                if (!peer.name.equals(doc.path("agent").textValue()) || !prices.isObject() || prices.size()>128)
                    throw new IllegalArgumentException("invalid catalog");
                prices.fields().forEachRemaining(e -> { id(e.getKey()); number(e.getValue()); });
                return Optional.ofNullable(prices.get(capability)).map(n -> new Candidate(peer.name, number(n)))
                    .filter(c -> c.price <= budget);
            }));
        }
        return CompletableFuture.allOf(polls.values().toArray(CompletableFuture[]::new)).handle((v,ex) -> {
            var matches = new ArrayList<Candidate>();
            var failed = new ArrayList<String>();
            polls.forEach((agent,f) -> {
                if (f.isCompletedExceptionally()) failed.add(agent);
                else f.join().ifPresent(matches::add);
            });
            matches.sort(Comparator.comparingLong(Candidate::price).thenComparing(Candidate::agent));
            return new Results(List.copyOf(matches), List.copyOf(failed));
        });
    }

    public CompletableFuture<Quote> quote(String request, String capability, long budget) {
        amount(budget);
        return call(JSON.createObjectNode().put("op","quote").put("request_id",id(request))
            .put("capability",id(capability))).thenApply(doc -> {
            var q = new Quote(id(doc.path("id").textValue()),id(doc.path("agent").textValue()),
                id(doc.path("request_id").textValue()),id(doc.path("capability").textValue()),
                number(doc.path("usd_cents")),number(doc.path("duration_ms")),number(doc.path("expires_at")));
            if (doc.size()!=7 || !request.equals(q.request) || !name.equals(q.agent) ||
                !capability.equals(q.capability) || q.price>budget || q.durationMs==0 ||
                q.expiresAt<=Instant.now().getEpochSecond()) throw new IllegalArgumentException("invalid quote");
            return q;
        });
    }

    public CompletableFuture<Quote> counter(Quote prior, long bid) {
        if (!name.equals(prior.agent) || amount(bid) >= amount(prior.price))
            throw new IllegalArgumentException("invalid counter");
        return call(JSON.createObjectNode().put("op","counter").put("request_id",id(prior.request))
            .put("capability",id(prior.capability)).put("id",id(prior.id)).put("bid",bid))
            .thenApply(doc -> {
                String next = id(doc.path("id").textValue());
                long price = number(doc.path("usd_cents"));
                if (doc.size()!=7 || prior.id.equals(next) || price < bid || price >= prior.price ||
                    !name.equals(doc.path("agent").textValue()) ||
                    !prior.request.equals(doc.path("request_id").textValue()) ||
                    !prior.capability.equals(doc.path("capability").textValue()) ||
                    prior.durationMs != number(doc.path("duration_ms")) ||
                    prior.expiresAt != number(doc.path("expires_at")) ||
                    prior.expiresAt <= Instant.now().getEpochSecond())
                    throw new IllegalArgumentException("invalid revision");
                return new Quote(next,name,prior.request,prior.capability,price,prior.durationMs,prior.expiresAt);
            });
    }

    public CompletableFuture<String> accept(Quote q, long budget) {
        if (!name.equals(q.agent) || amount(q.price)>amount(budget))
            return CompletableFuture.failedFuture(new IllegalArgumentException("provider or budget"));
        return call(JSON.createObjectNode().put("op","accept").put("id",id(q.id))
            .put("request_id",id(q.request)).put("capability",id(q.capability))
            .put("usd_cents",q.price)).thenApply(doc -> {
            if (doc.size()!=1 || !q.id.equals(doc.path("accepted").textValue()))
                throw new IllegalArgumentException("invalid receipt");
            return q.id;
        });
    }
}
