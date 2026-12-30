package com.kbime.android.calc

/**
 * Inline calculation candidates (spec §8): when the text before
 * the cursor ends with an arithmetic expression, offer "= result"
 * as a candidate. Pure parser, no eval, bounded input.
 *
 * Grammar: expr := term (('+'|'-') term)*; term := factor
 * (('*'|'/'|'%') factor)*; factor := number | '(' expr ')' |
 * ('-'|'+') factor. Numbers may contain thousands commas and one
 * decimal point. A trailing '=' is allowed and ignored.
 */
object InlineCalc {
    private const val MAX_LENGTH = 64

    /** The expression suffix of [beforeCursor], or null. */
    fun expressionSuffix(beforeCursor: String): String? {
        val tail = beforeCursor.takeLast(MAX_LENGTH)
        // Longest suffix made only of expression characters that
        // contains at least one operator and one digit.
        var start = tail.length
        while (start > 0) {
            val c = tail[start - 1]
            if (c.isDigit() || c in "+-*/%().,= ") start-- else break
        }
        var expr = tail.substring(start).trim()
        if (expr.endsWith("=")) expr = expr.dropLast(1).trim()
        if (expr.length < 3) return null
        if (expr.none { it.isDigit() }) return null
        if (expr.none { it in "+-*/%" }) return null
        // Must not be a lone signed number or a date-like fragment
        // with no real operation: require an operator between digits
        // or a closing paren.
        val hasBinaryOp = expr.indices.any { i ->
            expr[i] in "+-*/%" && i > 0 &&
                (expr[i - 1].isDigit() || expr[i - 1] == ')')
        }
        if (!hasBinaryOp) return null
        return expr
    }

    /** Evaluate [expression]; null on any parse/arithmetic error. */
    fun evaluate(expression: String): Double? {
        val parser = Parser(expression.replace(",", ""))
        val value = parser.parseExpr() ?: return null
        parser.skipSpaces()
        if (!parser.atEnd()) return null
        if (value.isNaN() || value.isInfinite()) return null
        return value
    }

    /** "= result" candidate for the text before the cursor, or null. */
    fun candidateFor(beforeCursor: String): Pair<String, String>? {
        val expr = expressionSuffix(beforeCursor) ?: return null
        val value = evaluate(expr) ?: return null
        return expr to "= ${format(value)}"
    }

    fun format(value: Double): String {
        if (value == value.toLong().toDouble() &&
            kotlin.math.abs(value) < 1e15
        ) {
            return value.toLong().toString()
        }
        var text = String.format(java.util.Locale.US, "%.10f", value)
        text = text.trimEnd('0').trimEnd('.')
        return text
    }

    private class Parser(private val input: String) {
        private var pos = 0

        fun atEnd(): Boolean = pos >= input.length

        fun skipSpaces() {
            while (pos < input.length && input[pos] == ' ') pos++
        }

        private fun peek(): Char? {
            skipSpaces()
            return input.getOrNull(pos)
        }

        fun parseExpr(): Double? {
            var value = parseTerm() ?: return null
            while (true) {
                when (peek()) {
                    '+' -> {
                        pos++
                        value += parseTerm() ?: return null
                    }
                    '-' -> {
                        pos++
                        value -= parseTerm() ?: return null
                    }
                    else -> return value
                }
            }
        }

        private fun parseTerm(): Double? {
            var value = parseFactor() ?: return null
            while (true) {
                when (peek()) {
                    '*' -> {
                        pos++
                        value *= parseFactor() ?: return null
                    }
                    '/' -> {
                        pos++
                        val divisor = parseFactor() ?: return null
                        if (divisor == 0.0) return null
                        value /= divisor
                    }
                    '%' -> {
                        pos++
                        val divisor = parseFactor() ?: return null
                        if (divisor == 0.0) return null
                        value %= divisor
                    }
                    else -> return value
                }
            }
        }

        private fun parseFactor(): Double? {
            return when (val c = peek()) {
                null -> null
                '(' -> {
                    pos++
                    val value = parseExpr() ?: return null
                    if (peek() != ')') return null
                    pos++
                    value
                }
                '-' -> {
                    pos++
                    parseFactor()?.let { -it }
                }
                '+' -> {
                    pos++
                    parseFactor()
                }
                else -> {
                    if (!c.isDigit() && c != '.') return null
                    val start = pos
                    var dots = 0
                    while (pos < input.length &&
                        (input[pos].isDigit() || input[pos] == '.')
                    ) {
                        if (input[pos] == '.') dots++
                        pos++
                    }
                    if (dots > 1) return null
                    input.substring(start, pos).toDoubleOrNull()
                }
            }
        }
    }
}
