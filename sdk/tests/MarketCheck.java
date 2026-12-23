import java.nio.file.*;
import java.security.*;
import java.security.cert.CertificateFactory;
import java.security.spec.PKCS8EncodedKeySpec;
import java.util.*;
import java.util.concurrent.*;
import javax.net.ssl.*;

public class MarketCheck {
    static void check(boolean b) { if (!b) throw new AssertionError(); }
    public static void main(String[] args) throws Exception {
        var cursor = new AnpCheckpoints(args[5],args[6],args[7],"source");
        var data = Files.readAllBytes(Path.of(args[8]));
        check(cursor.pending(data)==1);
        check(cursor.acknowledge(data)==1);
        check(cursor.pending(data)==0);
        var factory = CertificateFactory.getInstance("X.509");
        var store = KeyStore.getInstance(KeyStore.getDefaultType());
        store.load(null);
        try (var ca = Files.newInputStream(Path.of(args[2]))) {
            store.setCertificateEntry("ca",factory.generateCertificate(ca));
        }
        var trust = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
        trust.init(store);
        String pem = Files.readString(Path.of(args[1])).replaceAll("-----[^-]+-----","");
        var key = KeyFactory.getInstance("RSA").generatePrivate(
            new PKCS8EncodedKeySpec(Base64.getMimeDecoder().decode(pem)));
        try (var cert = Files.newInputStream(Path.of(args[0]))) {
            store.setKeyEntry("client",key,new char[0],
                new java.security.cert.Certificate[]{factory.generateCertificate(cert)});
        }
        var keys = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
        keys.init(store,new char[0]);
        var tls = SSLContext.getInstance("TLS");
        tls.init(keys.getKeyManagers(),trust.getTrustManagers(),null);
        var pool = Executors.newFixedThreadPool(3);
        try {
            int port = Integer.parseInt(args[3]);
            var p = new AnpMarket("north","127.0.0.1",port,args[4],tls,pool);
            var bad = new AnpMarket("north","127.0.0.1",port,"0".repeat(64),tls,pool);
            check(AnpMarket.find(List.of(bad),"java",5).join().unavailable().equals(List.of("north")));
            check(AnpMarket.find(List.of(p),"java",5).join().matches().equals(List.of(new AnpMarket.Candidate("north",5))));
            var q = p.quote("java-1","java",5).join();
            check(p.accept(q,4).isCompletedExceptionally());
            q = p.counter(q,1).join();
            check(q.price()==3);
            var a = p.accept(q,5);
            var b = p.accept(q,5);
            check(a.join().equals(q.id()) && b.join().equals(q.id()));
        } finally { pool.shutdownNow(); }
    }
}
