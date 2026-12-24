<?php
// What programs use of PHP. Must print the same on Linux and in URE: tests/browser/php.test.mjs. Runs in an empty folder.
declare(strict_types=1);
function part(string $name, callable $f): void { echo "== $name\n"; try { $f(); } catch (Throwable $e) { echo get_class($e), ": ", $e->getMessage(), "\n"; } }
enum Suit: string { case Hearts = "H"; case Spades = "S"; public function label(): string { return ucfirst(strtolower($this->name)); } }
final class Point { public function __construct(public readonly int $x = 0, public readonly int $y = 0) {} public function with(int ...$c): static { return new static(...[...get_object_vars($this), ...$c]); } }
class Endless { public function __toString(): string { return (string) new Endless; } }

part("language", function () {
    echo PHP_VERSION, " ", PHP_OS_FAMILY, " ", PHP_INT_SIZE >= 4 ? "ints" : "", " ", Suit::from("S")->label(), " ", (new Point(1, 2))->with(y: 5)->y, "\n";
    echo match (true) { 1 <=> 2 => "less", default => "?" }, " ", implode(",", array_map(fn($x) => $x ** 2, range(1, 5))), "\n";
    $g = (function () { $got = yield 1; echo "got $got\n"; yield from [2, 3]; return 4; })(); echo $g->current(); echo $g->send("it"); $g->next(); echo $g->current(); $g->next(); echo $g->getReturn(), "\n";
    try { echo new Endless; } catch (Error $e) { echo "no end: ", str_contains($e->getMessage(), "Maximum call stack size"), "\n"; }
    try { intdiv(1, 0); } catch (DivisionByZeroError $e) { echo $e->getMessage(), "\n"; } finally { echo "finally\n"; }
    $deep = function (int $n) use (&$deep) { return $n ? 1 + $deep($n - 1) : 0; }; echo $deep(50000), "\n";
});
part("fibers", function () {
    $f = new Fiber(function (int $x) { while (($x = Fiber::suspend($x * 2)) < 5); return "done"; }); echo $f->start(1), " ", $f->resume(3), " "; $f->resume(9); echo $f->getReturn(), "\n";
    $all = []; for ($i = 0; $i < 40; $i++) { $all[$i] = new Fiber(function () use ($i) { $s = 0; for ($k = 0; $k < 5; $k++) $s += Fiber::suspend($i); return $s; }); $all[$i]->start(); }
    for ($k = 1; $k <= 5; $k++) foreach ($all as $f) $f->resume($k); echo array_sum(array_map(fn($f) => $f->getReturn(), $all)), "\n";
    $f = new Fiber(function () { try { Fiber::suspend(); } catch (Exception $e) { echo "in the fiber: ", $e->getMessage(), "\n"; throw new LogicException("out again"); } }); $f->start(); try { $f->throw(new Exception("thrown in")); } catch (LogicException $e) { echo $e->getMessage(), "\n"; }
    $f = new Fiber(function () { try { Fiber::suspend(); } finally { echo "never resumed, but cleaned up\n"; } }); $f->start(); unset($f); gc_collect_cycles();
});
part("text and numbers", function () {
    echo preg_replace_callback('/\b(\w)(\w*)/u', fn($m) => mb_strtoupper($m[1]) . $m[2], "über alle maßen"), " ", mb_strlen("äöü"), " ", iconv("UTF-8", "ISO-8859-1", "ä") === "\xe4" ? "ok" : "no", "\n";
    printf("%05.2f|%-6s|%'*8d|%b|%e\n", 3.14159, "ab", 42, 10, 12345.678); echo json_encode(["a" => 0.1 + 0.2, "ü" => [true, null, "/"]], JSON_UNESCAPED_UNICODE), " ", json_decode('{"x":[1,2]}')->x[1], "\n";
    echo bcadd("99999999999999999999", "1"), " ", bcdiv("10", "3", 5), " ", hash("sha256", "x"), " ", crc32("abc"), " ", md5("a"), "\n"; mt_srand(5); echo mt_rand(1, 100), " ", mt_rand(1, 100), " ", (new Random\Randomizer(new Random\Engine\Xoshiro256StarStar(3)))->getInt(1, 1000), "\n";
    echo (new DateTimeImmutable("2024-02-29 12:00", new DateTimeZone("Europe/Berlin")))->modify("+1 year")->format(DATE_ATOM), " ", (new DateTime("2020-01-01"))->diff(new DateTime("2024-03-05"))->format("%y %m %d"), "\n"; echo unserialize(serialize(new Point(3, 4)))->y, "\n";
});
part("files", function () {
    file_put_contents("a.txt", "one\ntwo\nthree\n"); echo count(file("a.txt")), " ", filesize("a.txt"), " "; $f = fopen("a.txt", "r+"); fseek($f, 4); echo trim(fgets($f)), " ", flock($f, LOCK_EX) ? "locked" : "", "\n"; fclose($f);
    mkdir("d/e", 0755, true); rename("a.txt", "d/e/b.txt"); symlink("b.txt", "d/e/l"); foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("d", FilesystemIterator::SKIP_DOTS), RecursiveIteratorIterator::SELF_FIRST) as $p) $n[] = "$p"; sort($n); echo implode(" ", $n), " ", readlink("d/e/l"), "\n";
    $z = new ZipArchive; $z->open("a.zip", ZipArchive::CREATE); $z->addFromString("x/y.txt", str_repeat("zip ", 100)); $z->close(); $z->open("a.zip"); echo strlen($z->getFromName("x/y.txt")), " ", $z->statIndex(0)["comp_size"] < 40 ? "packed" : "", "\n"; echo strlen(gzdecode(gzencode(str_repeat("a", 10000)))), " ", file_get_contents("compress.zlib://data:,plain"), "\n";
    $c = fopen("php://memory", "w+"); fputcsv($c, ["a b", 'q"q', "1,2"], escape: ""); rewind($c); echo stream_get_contents($c); $i = new finfo(FILEINFO_MIME_TYPE); echo $i->file("a.zip"), "\n";
    (new PharData("t.tar"))->addFromString("in.txt", "from a tar"); echo file_get_contents("phar://t.tar/in.txt"), "\n";
});
part("databases and XML", function () {
    $db = new Pdo\Sqlite("sqlite:data.db"); $db->exec("create table t(a integer primary key, b text)"); $s = $db->prepare("insert into t(b) values(?)"); foreach (["x", "y", "ü"] as $v) $s->execute([$v]); $db->beginTransaction(); $db->exec("delete from t"); $db->rollBack();
    $db->createFunction("twice", fn($x) => $x . $x); foreach ($db->query("select a, twice(b) as b from t order by a desc", PDO::FETCH_ASSOC) as $r) echo json_encode($r, JSON_UNESCAPED_UNICODE); echo "\n"; try { $db->exec("nonsense"); } catch (PDOException $e) { echo $e->getMessage(), "\n"; }
    $x = simplexml_load_string("<a><b c='1'>text</b><b c='2'/></a>"); echo $x->b[1]["c"], " ", count($x->xpath("//b[@c>1]")), " "; $d = new DOMDocument; $d->loadHTML("<p>Hi <b>there</b>"); echo $d->getElementsByTagName("b")[0]->textContent, " ", Dom\HTMLDocument::createFromString("<!doctype html><p class=x>new", 0)->querySelector("p.x")->textContent, "\n";
    $w = new XMLWriter; $w->openMemory(); $w->startElement("r"); $w->writeAttribute("k", "<v>"); $w->endElement(); echo $w->outputMemory(), " "; libxml_use_internal_errors(true); echo simplexml_load_string("<a><b></a>") === false ? trim(libxml_get_errors()[0]->message) : "", "\n";
});
part("processes and signals", function () {
    echo shell_exec("echo from a shell"); exec("exit 3", $o, $code); echo $code, " "; $p = proc_open(["cat"], [["pipe", "r"], ["pipe", "w"]], $io); fwrite($io[0], "through cat"); fclose($io[0]); echo stream_get_contents($io[1]), " ", proc_close($p), "\n";
    [$a, $b] = stream_socket_pair(STREAM_PF_UNIX, STREAM_SOCK_STREAM, 0); $pid = pcntl_fork(); if (!$pid) { fwrite($b, "from the child"); fclose($b); exit(7); } fclose($b); pcntl_waitpid($pid, $st); echo stream_get_contents($a), " ", pcntl_wexitstatus($st), "\n";
    pcntl_async_signals(true); $got = 0; pcntl_signal(SIGALRM, function () use (&$got) { $got++; }); pcntl_alarm(1); $n = 0; while (!$got) $n++; echo "a busy loop heard the alarm: ", $n > 1000 ? "yes" : "no", "\n"; pcntl_signal(SIGUSR1, function (int $s) { echo "signal $s\n"; }); posix_kill(getmypid(), SIGUSR1);
    $f = new Fiber(function () { Fiber::suspend(); echo "not in the child\n"; }); $f->start(); $pid = pcntl_fork(); if (!$pid) { echo "a child of a program with fibers\n"; posix_kill(getmypid(), SIGKILL); } pcntl_waitpid($pid, $st); echo pcntl_wtermsig($st), "\n"; $f->resume();
    $f = new Fiber(function () { Fiber::suspend(); }); $f->start(); $pid = pcntl_fork(); if (!$pid) { echo "a child leaves, though a fiber waits\n"; exit(4); } pcntl_waitpid($pid, $st); echo pcntl_wexitstatus($st), "\n"; $f->resume();
    $f = new Fiber(function () { $pid = pcntl_fork(); if (!$pid) { register_shutdown_function(function () { echo "and what it left for its end\n"; }); echo "a child made in a fiber\n"; exit(5); } pcntl_waitpid($pid, $st); return pcntl_wexitstatus($st); }); $f->start(); echo $f->getReturn(), "\n";
    pcntl_signal(SIGUSR1, function () { echo "heard in ", Fiber::getCurrent() ? "the fiber" : "the script", "\n"; }); $f = new Fiber(function () { posix_kill(getmypid(), SIGUSR1); echo "after it\n"; pcntl_sigprocmask(SIG_BLOCK, [SIGUSR1]); posix_kill(getmypid(), SIGUSR1); Fiber::suspend(); echo "again\n"; });
    $f->start(); echo "held\n"; pcntl_sigprocmask(SIG_UNBLOCK, [SIGUSR1]); $f->resume(); posix_kill(getmypid(), SIGUSR1);
});
part("sockets", function () {
    $s = stream_socket_server("tcp://127.0.0.1:0"); $at = stream_socket_get_name($s, false); $c = stream_socket_client("tcp://$at"); $t = stream_socket_accept($s); fwrite($c, "ping\n"); echo fgets($t); fwrite($t, "pong\n"); $r = [$c]; $w = $e = null; echo stream_select($r, $w, $e, 5), " ", fgets($c);
    $u = socket_create(AF_INET, SOCK_DGRAM, SOL_UDP); socket_bind($u, "127.0.0.1"); socket_getsockname($u, $h, $port); socket_sendto($u, "to myself", 9, 0, "127.0.0.1", $port); socket_recvfrom($u, $got, 99, 0, $from, $fp); echo $got, " ", $fp === $port, "\n"; echo gethostbyname("localhost"), "\n";
    $k = openssl_pkey_new(["private_key_bits" => 1024]); openssl_sign("text", $sig, $k); echo openssl_verify("text", $sig, openssl_pkey_get_details($k)["key"]), " ", openssl_decrypt(openssl_encrypt("secret", "aes-256-gcm", str_repeat("k", 32), 0, str_repeat("i", 12), $tag), "aes-256-gcm", str_repeat("k", 32), 0, str_repeat("i", 12), $tag), " ", password_verify("p", password_hash("p", PASSWORD_BCRYPT, ["cost" => 4])), "\n";
});
register_shutdown_function(function () { echo "at the end: ", error_get_last()["message"] ?? "", "\n"; });
set_time_limit(1); while (true);
