# What Ruby shares with the system, and its standard library. Prints the same as on Linux.
require 'openssl'; require 'json'; require 'yaml'; require 'zlib'; require 'socket'; require 'date'; require 'bigdecimal'; require 'open3'; require 'ripper'; require 'digest'; require 'strscan'; require 'nkf'; require 'timeout'; require 'tempfile'; require 'io/console'; require 'racc/parser'; require 'etc'; require 'erb'; require 'csv'; require 'set'; require 'securerandom'
$stdout.sync = true
p OpenSSL::Digest::SHA256.hexdigest('a')[0, 8], JSON.parse('{"a":[1,2.5,null]}'), YAML.load("a: [1, b]\nc: 2"), Zlib.gunzip(Zlib.gzip('z' * 1000)).size, BigDecimal('0.1') + BigDecimal('0.2') == BigDecimal('0.3')
p Date.new(2026, 12, 23).cwday, Digest::MD5.hexdigest('a'), Ripper.sexp('1 + 1')[1][0][0], NKF.nkf('-w', "\x82\xA0".b), Racc::Parser::Racc_Runtime_Type, CSV.parse("a,\"b\nc\"").first, ERB.new('<%= 1 + 1 %>').result, SecureRandom.hex(4).size
key = OpenSSL::PKey::RSA.new(1024); p key.public_key.verify('SHA256', key.sign('SHA256', 'text'), 'text')
p Open3.capture2e('tr a-z A-Z; echo err >&2; exit 4', stdin_data: 'abc').then { |o, s| [o, s.exitstatus] }, `echo sub`, $?.success?
IO.popen(['cat'], 'r+') { |i| i.write 'pop'; i.close_write; p i.read }
r, w = IO.pipe; pid = fork { r.close; w.puts "child #{Process.ppid == Process.pid}"; exit! 3 }; w.close; Process.wait pid; p r.read, $?.exitstatus
trap(:USR1) { puts 'signal' }; Process.kill :USR1, Process.pid; sleep 0.05
p((Timeout.timeout(0.2) { loop {} } rescue $!.class), (Timeout.timeout(0.2) { sleep } rescue $!.class))
q = Queue.new; m = Mutex.new; n = 0; ts = 8.times.map { |i| Thread.new { 100.times { m.synchronize { n += 1 } }; q << i } }; ts.each(&:join); p n, q.size, Thread.new { Thread.current[:a] = 1; raise 'in a thread' rescue $!.message }.value
s = TCPServer.new('127.0.0.1', 0); t = Thread.new { c = s.accept; c.puts c.gets.upcase; c.close }; c = TCPSocket.new('127.0.0.1', s.addr[1]); c.puts 'hello'; p c.gets; t.join
u = UNIXSocket.pair; u[0] << 'pair'; u[0].close; p u[1].read
f = Fiber.new { |x| y = Fiber.yield(x * 2); y + 1 }; p f.resume(4), f.resume(10); e = [1, 2, 3].each; p e.next, e.next, e.peek; p 300.times.map { |i| Fiber.new { Fiber.yield i; i * 2 } }.each(&:resume).sum(&:resume)
def child = (pid = fork { exit!(yield) }; Process.wait pid; $?.exitstatus || $?.termsig)
old = 20.times.map { |i| Fiber.new { Fiber.yield i } }.each(&:resume); p child { old = nil; GC.start; Fiber.new { 5 }.resume + [6].each.next }, Fiber.new { child { GC.start; 7 } }.resume, Thread.new { child { GC.start; Thread.new { 8 }.value } }.value, fork { }.then { |pid| Process.wait pid; $?.to_i }
require 'pty'; require 'io/console'
PTY.spawn('read a; echo "got $a"; test -t 0 && test -t 1 && echo a terminal; stty size; exit 3') { |r, w, pid| r.winsize = [30, 90]; w.puts 'typed'; t = +''; begin; loop { t << r.readpartial(99) }; rescue EOFError, Errno::EIO => e; p t, e.class; end; Process.wait pid; p $?.exitstatus }
PTY.open { |m, s| s.raw!; m << "a\nb"; p s.readpartial(9), s.tty?, s.path.sub(/\d+/, 'N'), m.winsize; s.puts 'x'; p m.gets }
Tempfile.create('x') { |t| t << 'text'; t.flush; p File.size(t.path), File.stat(t.path).mode.to_s(8) }
Dir.mkdir 'd'; File.write 'd/é', 'x'; p Dir.children('d'), Dir.glob('d/*'); File.symlink 'é', 'd/l'; p File.readlink('d/l'), File.realpath('d/l').end_with?('d/é')
Ractor.new { Ractor.receive * 2 }.then { |a| a << 21; p a.value }
p ObjectSpace.each_object(Class).count > 500, GC.stat[:count] >= 0, 'é'.encode('EUC-JP', undef: :replace).bytes, Encoding.list.size, 10**40, Rational(1, 3), Complex('1+2i'), 'ß'.upcase, 1.23e-5, 'a-b'.tr('a-b', 'x'), '%05.2f|%-5s|%x' % [3.14159, 'ab', 255]
p Time.at(0).utc, Time.utc(2026, 12, 23).strftime('%F %A'), Etc.getpwuid.nil?, $0, __FILE__, ARGV; warn 'to stderr'
case { a: 1, b: [1, { c: 2 }] }; in { b: [Integer => i, { c: }] } then p [i, c] end; Data.define(:x, :y).new(x: 1, y: 2).then { |d| p d.with(y: 3).to_h }
def deep(n) = [1].each { deep(n + 1) }
begin; deep 0; rescue SystemStackError => e; p e.class, e.message; end
a = []; 5000.times { a = [a] }; p a.inspect.size, Marshal.load(Marshal.dump(a)) == a, eval('(' * 2000 + '1' + ')' * 2000)
at_exit { puts 'at exit' }; raise ArgumentError, 'the end'
