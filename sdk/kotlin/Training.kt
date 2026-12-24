// What the compiler sees when the archive of its classes is written (archive.mjs). It should use many parts of the language, not do anything useful.
package training

import java.io.File
import kotlin.concurrent.thread
import kotlin.properties.Delegates
import kotlin.reflect.KProperty

sealed interface Shape { val name: String get() = this::class.simpleName ?: "?" }
data class Square(val side: Double) : Shape
data class Circle(val r: Double) : Shape
data object Nothing : Shape
enum class Colour(val rgb: Int) { RED(0xff0000), GREEN(0x00ff00); companion object { fun of(n: Int) = entries.firstOrNull { it.rgb == n } } }
@JvmInline value class Metres(val n: Double) { operator fun plus(o: Metres) = Metres(n + o.n) }
annotation class Marked(val why: String = "")
typealias Table<K> = Map<K, List<Shape>>

abstract class Animal(protected val name: String) { abstract fun sound(): String; open fun say() = "$name says ${sound()}" }
class Dog(name: String) : Animal(name) { override fun sound() = "woof" }
class Box<out T : Any>(private val inner: T) { fun <R> map(f: (T) -> R): R = f(inner) }
class Loud<T>(var value: T) { operator fun getValue(o: Any?, p: KProperty<*>) = value; operator fun setValue(o: Any?, p: KProperty<*>, v: T) { value = v } }
class Settings(m: Map<String, Any?>) { val host: String by m; var tries by Delegates.observable(0) { _, a, b -> println("$a to $b") }; val slow by lazy { 42 }; var odd by Loud("x"); lateinit var later: String }
interface Greeter { fun greet(who: String): String }
class Polite(g: Greeter) : Greeter by g

fun area(s: Shape) = when (s) { is Square -> s.side * s.side; is Circle -> Math.PI * s.r * s.r; Nothing -> 0.0 }
fun String.shout(times: Int = 1) = uppercase() + "!".repeat(times)
infix fun Int.pow(n: Int): Long { var r = 1L; repeat(n) { r *= this }; return r }
inline fun <reified T> Iterable<*>.only() = filterIsInstance<T>()
tailrec fun gcd(a: Int, b: Int): Int = if (b == 0) a else gcd(b, a % b)
suspend fun later(n: Int): Int = if (n > 0) later(n - 1) + 1 else 0
fun numbers() = sequence { var a = 1; while (true) { yield(a); a *= 2 } }
fun build(f: StringBuilder.() -> Unit) = StringBuilder().apply(f).toString()

@Marked("tried") fun main(args: Array<String>) {
    val shapes = listOf(Square(2.0), Circle(1.0), Nothing); val table: Table<Boolean> = shapes.groupBy { area(it) > 3 }
    for ((big, list) in table) println("$big: ${list.joinToString { it.name }}")
    val (side) = shapes.first() as Square; var count = 0; do { count++; if (count == 3) continue } while (count < 5)
    outer@ for (i in 0..10 step 2) for (j in 10 downTo i) { if (i * j > 20) break@outer }
    try { require(count < 0) { "no: $count" } } catch (e: IllegalArgumentException) { println(e.message) } finally { println(side) }
    val greeter = object : Greeter { override fun greet(who: String) = "Hello, $who" }; println(Polite(greeter).greet(args.getOrNull(0) ?: "you"))
    println(numbers().takeWhile { it < 100 }.map { it pow 2 }.toList()); println(build { append("a").append('b'); appendLine() })
    thread { println("thread".shout(2)) }.join(); println(Colour.of(0xff0000)?.name?.lowercase()); println((Metres(1.0) + Metres(2.0)).n)
    val s = Settings(mapOf("host" to "here")); s.tries++; s.odd = "y"; s.later = """raw ${'$'} text""".trimIndent(); println("${s.host} ${s.slow} ${s.later}")
    println(Box(5).map { it + 1 }); println(listOf(1, "a", 2L).only<String>()); println(gcd(12, 18)); println(Dog("Rex").say()); println(::area.name)
    File("training.txt").takeIf { it.exists() }?.useLines { l -> l.forEachIndexed { i, x -> println("$i $x") } }
    val a: Array<IntArray> = Array(3) { IntArray(3) { i -> i * it } }; println(a.sumOf { it.sum() }); println(if (a is Any) 1u shl 3 else 0x7fuL.toUInt())
}
