import java.io.FileInputStream;
import java.security.KeyStore;
import java.security.cert.CertificateFactory;
import javax.net.ssl.*;

public class SessionCheck {
    public static void main(String[] args) throws Exception {
        var roots = KeyStore.getInstance(KeyStore.getDefaultType());
        roots.load(null);
        try (var file = new FileInputStream(args[0])) {
            roots.setCertificateEntry("fixture", CertificateFactory.getInstance("X.509").generateCertificate(file));
        }
        var trust = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
        trust.init(roots);
        var tls = SSLContext.getInstance("TLS");
        tls.init(null, trust.getTrustManagers(), null);
        int port = Integer.parseInt(args[1]), code = Integer.parseInt(args[2]);
        int limit = AnpSession.discover(tls,"127.0.0.1",port,code);
        try (var session = AnpSession.connect(tls,"127.0.0.1",port,code,true)) {
            if (limit != session.limit()) throw new AssertionError();
            session.send(42,session.receive(42));
        }
    }
}
