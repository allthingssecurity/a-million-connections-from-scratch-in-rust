# Chapter 14: Servers you know: nginx, Redis, Netty, Kafka and ScyllaDB

This folder holds chapter 14's scripts and the settings it runs nginx and Kafka with. mela gets no new feature in this
chapter; its version is 0.14.0, and its load tool has one fix (`mela/src/echoload.rs`: a busy phone whose answer is
already back asks again in a loop, not by calling itself, which overflowed the tool's stack against Netty). The new
server is Netty's echo server, the shortest we could write with it, in `referees/netty-echo/NettyEcho.java`; it builds
against Netty 4.2.22 and 4.1.142 alike.

- `nginx/nginx.conf`: chapter 9's nginx with two workers, on 127.0.0.1:10080. `nginx-lock.conf` adds
  `accept_mutex on;`, `nginx-reuseport.conf` adds `reuseport` to the `listen` line, and `nginx-aio.conf` adds
  `aio threads;`. Each serves chapter 9's `www` folder.
- `kafka.properties`: one Kafka 4.4.0 broker in KRaft mode, on 127.0.0.1:10092 (and 10093 for its controller), its
  data in `lab/out/ch14/kafka`.
- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch14-servers-you-know/byhand.py` from the `code` folder; `--answers` adds the answers to
  "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch14-vm-*.txt`. It is for the author and the
  verifiers; you do not need it.

Every step runs inside the lab VM, `mela-lab`, from `~/work/scale-book/code`, after the lab script's `web`, `broker`
and `java` parts (chapters 9, 10 and 13) and this chapter's `netty` and `kafka` parts:

```
sh code/lab/linux-box.sh setup netty kafka
```

`netty` fetches 14 jars from Maven Central into `~/netty` (7 for each version) and checks each one's SHA-256; `kafka`
fetches Kafka 4.4.0 from the Apache archive, checks its SHA-512 and unpacks it into `~/kafka_2.13-4.4.0` (135 MB). No
Maven or Gradle is needed. On your own Linux machine instead (Choice B), run
`sudo sh code/lab/inside-lab-vm-setup.sh netty kafka` there, and every step as written. Ctrl-C stops a server. Start
the server first, then the client.

```
# Step 1 (14.1): nginx with two workers. Terminal 1:
mkdir -p ch14-servers-you-know/nginx/tmp
nginx -p "$PWD/ch14-servers-you-know/nginx/" -c nginx.conf -e stderr
# terminal 2: the processes, the listening line, one request
ps -o pid,ppid,nlwp,cmd -C nginx
ss -tlnp '( sport = :10080 )'
curl -s -o /dev/null -w '%{http_code} %{size_download}\n' http://127.0.0.1:10080/gudiya.photo
# every nginx process's calls for one request: Ctrl-C the nginx in terminal 1,
# start it again under strace -f (the master and both workers, no sudo
# needed), run the curl above again, then Ctrl-C, and read nginx.trace from
# the accept4 on; the worker that took the call is the one with the accept4
strace -f -tt -o nginx.trace nginx -p "$PWD/ch14-servers-you-know/nginx/" -c nginx.conf -e stderr

# Step 2 (14.2): the same with the accept lock, and with reuseport: stop step
# 1's nginx (Ctrl-C), start one of these, and repeat step 1's terminal 2
nginx -p "$PWD/ch14-servers-you-know/nginx/" -c nginx-lock.conf -e stderr
nginx -p "$PWD/ch14-servers-you-know/nginx/" -c nginx-reuseport.conf -e stderr

# Step 3 (14.3): wrk against two workers (step 1's nginx), 100 lines for 10 s,
# and each worker's CPU seconds before and after
wrk -t 4 -c 100 -d 10s http://127.0.0.1:10080/gudiya.photo
for w in $(pgrep -f 'nginx: worker'); do awk '{print $14 + $15}' /proc/$w/stat; done

# Step 4 (14.4): nginx's back room: 33 threads a worker
nginx -p "$PWD/ch14-servers-you-know/nginx/" -c nginx-aio.conf -e stderr
ps -L -o pid,tid,comm -C nginx | awk '{print $1}' | sort | uniq -c

# Step 5 (14.5): Redis's one loop. Terminal 1:
redis-server --port 10379 --bind 127.0.0.1 --save '' --appendonly no
# terminal 2: its threads, then one SET under strace
ps -L -o tid,comm -p $(pgrep redis-server)
sudo strace -tt -p $(pgrep redis-server) -e trace=epoll_pwait,accept4,read,write,close
redis-cli -p 10379 SET notice-1 "Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent."

# Step 6 (14.6): io threads: restart terminal 1's server with --io-threads 4
redis-server --port 10379 --bind 127.0.0.1 --save '' --appendonly no --io-threads 4
redis-benchmark -p 10379 -t set,get -n 1000000 -c 100 --threads 4 -q

# Step 7 (14.7): the append-only file, on the VM's disk, each setting in turn
mkdir -p lab/out/ch14/aof
redis-server --port 10379 --bind 127.0.0.1 --save '' --dir lab/out/ch14/aof --appendonly yes --appendfsync always
redis-benchmark -p 10379 -t set -n 200000 -c 100 -q
sudo strace -f -c -p $(pgrep redis-server)    # Ctrl-C after another redis-benchmark

# Step 8 (14.8): Netty's echo server, built against Netty 4.2.22, then
# Chetan's lakh of phones. Terminal 1:
mkdir -p lab/out/ch14/netty
CP=$(ls ~/netty/4.2.22.Final/*.jar | tr '\n' ':')lab/out/ch14/netty
javac -Xlint:-deprecation -d lab/out/ch14/netty -cp "$CP" referees/netty-echo/NettyEcho.java
ulimit -n 250000
java --enable-native-access=ALL-UNNAMED -cp "$CP" NettyEcho epoll 10000
# terminal 2:
ulimit -n 250000
cargo run -q --release -- load --echo --port 10000 --phones 100000 --from-ips 64 --every 10000 --busy 10000 --for 10 --threads 4 --watch $(pgrep -f NettyEcho)
# the same with nio for epoll in terminal 1, and with chapter 8's desk:
cargo run -q --release -- desk --port 10000
# Netty 4.1 instead: ~/netty/4.1.142.Final and its own output folder

# Step 9 (14.9): Kafka, one broker. Terminal 1:
K=~/kafka_2.13-4.4.0/bin
$K/kafka-storage.sh format --standalone -t $($K/kafka-storage.sh random-uuid) -c ch14-servers-you-know/kafka.properties
KAFKA_HEAP_OPTS='-Xmx1G -Xms1G' $K/kafka-server-start.sh ch14-servers-you-know/kafka.properties
# terminal 2: its threads by name, a topic, 100,000 records in and out
jcmd $(pgrep -f kafka.Kafka) Thread.print | grep -E '^"(data-plane|.*acceptor)' | cut -d '"' -f 2 | sort
$K/kafka-topics.sh --bootstrap-server 127.0.0.1:10092 --create --topic notices --partitions 1 --replication-factor 1
$K/kafka-producer-perf-test.sh --topic notices --num-records 100000 --record-size 88 --throughput -1 --producer-props bootstrap.servers=127.0.0.1:10092 acks=1
sudo strace -f -tt -e trace=sendfile -p $(pgrep -f kafka.Kafka) &
$K/kafka-console-consumer.sh --bootstrap-server 127.0.0.1:10092 --topic notices --from-beginning --max-messages 3
# afterwards: stop the broker (Ctrl-C), then delete its data
rm -rf lab/out/ch14/kafka
```

ScyllaDB is not run: section 14.10 describes it from its documents and Seastar's source, because its licence limits
who may run it and how its numbers may be published (`research/scylla-seastar.md`, section 7).
