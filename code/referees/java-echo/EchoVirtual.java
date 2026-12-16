// The referee for chapter 13: Java's virtual threads (JEP 444, Java 21),
// the shortest echo server we could write with them. One virtual thread
// per phone and a read that looks as if it waits, the way chapter 1's
// server did. Underneath, a poller thread waits for every phone in epoll
// (kqueue on the Mac).
//
//   java -cp OUT EchoVirtual [PORT [PORTS]]   (127.0.0.1, 10000, 1 port)
//
// Once a second it prints what it holds.
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.management.ManagementFactory;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.util.concurrent.atomic.AtomicLong;

public class EchoVirtual {
    static final AtomicLong phones = new AtomicLong();

    public static void main(String[] args) throws Exception {
        int port = args.length > 0 ? Integer.parseInt(args[0]) : 10000;
        int ports = args.length > 1 ? Integer.parseInt(args[1]) : 1;
        for (int k = 0; k < ports; k++) {
            ServerSocket server = new ServerSocket(port + k, 1024,
                    InetAddress.getLoopbackAddress());
            Thread.ofVirtual().start(() -> answer(server));
        }
        System.out.printf("java virtual threads: listening on 127.0.0.1:%d, "
                + "%d port(s), Java %s%n", port, ports, Runtime.version());
        while (true) {
            Thread.sleep(1000);
            Runtime rt = Runtime.getRuntime();
            System.out.printf("java virtual threads: phones %d, threads %d; "
                    + "heap used %d KiB%n", phones.get(),
                    ManagementFactory.getThreadMXBean().getThreadCount(),
                    (rt.totalMemory() - rt.freeMemory()) / 1024);
        }
    }

    // Takes every phone that calls one port and gives it a virtual thread.
    static void answer(ServerSocket server) {
        while (true) {
            try {
                Socket phone = server.accept();
                Thread.ofVirtual().start(() -> echo(phone));
            } catch (IOException e) {
                System.err.println("java virtual threads: " + e);
            }
        }
    }

    // One phone's whole life: read, write back, until it hangs up.
    static void echo(Socket phone) {
        phones.incrementAndGet();
        try (phone) {
            InputStream in = phone.getInputStream();
            OutputStream out = phone.getOutputStream();
            byte[] buf = new byte[128];
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
            }
        } catch (IOException e) {
            // a phone that went away: nothing to do but let it go
        } finally {
            phones.decrementAndGet();
        }
    }
}
