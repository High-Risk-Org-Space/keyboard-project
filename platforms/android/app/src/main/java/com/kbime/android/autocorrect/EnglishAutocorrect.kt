package com.kbime.android.autocorrect

/**
 * Small, auditable English autocorrect for the Android host.
 *
 * Scope is deliberately narrow:
 * - a hand-written list of common words (below, roughly frequency-ordered,
 *   no third-party wordlist), plus explicit contraction fixes;
 * - correction only when the typed word is not in the list and exactly the
 *   best edit-distance-1 neighbour (delete / transpose / replace / insert)
 *   is; ties break toward the more frequent word;
 * - capitalization pattern of the typed word is preserved;
 * - words with digits, apostrophes (other than known contractions), or
 *   all-caps acronyms are left alone.
 *
 * The service only calls this in English mode, in non-sensitive fields,
 * when the user has autocorrect enabled. Nothing is recorded or sent.
 */
object EnglishAutocorrect {

    /**
     * Returns the corrected word, or null if [word] should stay as typed.
     * [preferredSubstitutions] are letters adjacent on the keyboard to the
     * last key tapped; a fix that substitutes one of those letters (the
     * classic fat-finger case) is scored ahead of equally frequent fixes.
     */
    fun correct(word: String, preferredSubstitutions: Set<Char> = emptySet()): String? {
        if (word.isEmpty() || word.length > 24) return null
        if (word.any { it.isDigit() }) return null
        val lower = word.lowercase()
        CONTRACTIONS[lower]?.let { return applyCase(word, it) }
        if (word.length < 2) return null
        if (lower in WORD_SET) return null
        // Leave acronyms (NASA, OK) and mixed-case identifiers alone.
        if (word.all { it.isUpperCase() } && word.length <= 5) return null
        if (word.drop(1).any { it.isUpperCase() }) return null
        if (lower.contains('\'')) return null

        var best: String? = null
        var bestScore = Int.MAX_VALUE
        for (candidate in edits1(lower)) {
            val rank = WORD_RANK[candidate] ?: continue
            // Penalize shorter candidates: "adress" is "address" (missing
            // letter), not "dress" (extra letter), despite dress ranking
            // slightly higher in the frequency list.
            var score = rank + maxOf(0, lower.length - candidate.length) * 400
            if (preferredSubstitutions.isNotEmpty() &&
                candidate.length == lower.length
            ) {
                val diff = lower.indices.filter { lower[it] != candidate[it] }
                if (diff.size == 1 && candidate[diff[0]] in preferredSubstitutions) {
                    score -= 250
                }
            }
            if (score < bestScore) {
                bestScore = score
                best = candidate
            }
        }
        val fixed = best ?: return null
        return applyCase(word, fixed)
    }

    /** True when [beforeCursor] ends a sentence (or is empty), so the next letter capitalizes. */
    fun shouldCapitalize(beforeCursor: CharSequence?): Boolean {
        if (beforeCursor.isNullOrEmpty()) return true
        val text = beforeCursor.toString()
        if (text.endsWith("\n")) return true
        val trimmed = text.trimEnd(' ', '\t')
        if (trimmed.isEmpty()) return true
        // Only capitalize right after sentence punctuation + space, or at start.
        if (trimmed.length == text.length) return false
        val last = trimmed.last()
        return last == '.' || last == '!' || last == '?' || last == '。'
    }

    /**
     * True when a space press should become ". " instead: text before the
     * cursor ends with "<letter> " (one trailing space after a word).
     */
    fun shouldDoubleSpacePeriod(beforeCursor: CharSequence?): Boolean {
        if (beforeCursor.isNullOrEmpty() || beforeCursor.length < 2) return false
        val text = beforeCursor.toString()
        if (!text.endsWith(" ") || text.endsWith("  ")) return false
        val beforeSpace = text[text.length - 2]
        return beforeSpace.isLetter()
    }

    /** QWERTY neighbours of [c] (lowercase), for fat-finger bias. */
    fun neighborsOf(c: Char): Set<Char> = ADJACENCY[c.lowercaseChar()] ?: emptySet()

    /**
     * Known words one edit away from [word] (most frequent first),
     * excluding the word itself. Used to pad the suggestion bar when a
     * complete word has no longer completions and would otherwise show
     * as a lone literal. Case pattern of [word] is preserved.
     */
    fun neighbours(word: String, limit: Int = 6): List<String> {
        if (word.length < 2 || limit <= 0) return emptyList()
        val lower = word.lowercase()
        val found = LinkedHashSet<String>()
        for (candidate in edits1(lower)) {
            if (candidate != lower && candidate in WORD_SET) found.add(candidate)
        }
        return found
            .sortedBy { WORD_RANK[it] ?: Int.MAX_VALUE }
            .take(limit)
            .map { applyCase(word, it) }
    }

    /**
     * Pad an English suggestion list so a complete/exact word never
     * shows alone. Pure logic: [initial] is what the caller already
     * has (literal first, then autocorrect fix, then dictionary
     * completions); [extraCompletions] are completions of the word
     * minus its last letter (from the dictionary lexicon), kept only
     * when they share all but the last two letters with [word] so they
     * stay plausible. If still short of [minCount], edit-distance-1
     * neighbours, wordlist completions of the shortened word, common
     * word forms (+s/+ed/+ing/…), and same-prefix words fill in, in
     * that order. Duplicates (case-insensitive) are dropped and the
     * result is capped at [limit].
     */
    fun fillSuggestions(
        word: String,
        initial: List<String>,
        extraCompletions: List<String> = emptyList(),
        limit: Int = 10,
        minCount: Int = 4
    ): List<String> {
        val out = ArrayList<String>()
        val seen = HashSet<String>()
        fun add(candidate: String) {
            val key = candidate.lowercase()
            if (candidate.isNotBlank() && seen.add(key)) out.add(candidate)
        }
        initial.forEach(::add)
        if (out.size >= minCount || word.length < 2) return out.take(limit)

        val lower = word.lowercase()
        val sharedPrefix = maxOf(1, lower.length - 2)
        extraCompletions
            .filter { it.lowercase().startsWith(lower.take(sharedPrefix)) }
            .forEach(::add)
        if (out.size >= minCount) return out.take(limit)

        neighbours(word).forEach(::add)
        if (out.size >= minCount) return out.take(limit)

        // Wordlist completions of the word with its tail trimmed.
        for (trim in 1..2) {
            if (lower.length - trim < 2) break
            val prefix = lower.dropLast(trim)
            WORDS.asSequence()
                .filter { it.length > prefix.length && it.startsWith(prefix) }
                .take(6)
                .forEach { add(applyCase(word, it)) }
            if (out.size >= minCount) return out.take(limit)
        }

        wordForms(word).forEach(::add)
        if (out.size >= minCount) return out.take(limit)

        // Last resort: frequent words sharing the opening letters,
        // closest shared prefix first, then frequency.
        val head = lower.take(minOf(3, lower.length - 1))
        if (head.isNotEmpty()) {
            WORDS.asSequence()
                .filter { it != lower && it.startsWith(head) }
                .sortedWith(
                    compareByDescending<String> { commonPrefixLength(it, lower) }
                        .thenBy { WORD_RANK[it] ?: Int.MAX_VALUE }
                )
                .take(6)
                .forEach { add(applyCase(word, it)) }
        }
        return out.take(limit)
    }

    /** Common inflected forms of [word] (plural/possessive/-ing), case preserved. */
    fun wordForms(word: String): List<String> {
        val lower = word.lowercase()
        if (lower.length < 3 || lower.any { !it.isLetter() }) return emptyList()
        val forms = LinkedHashSet<String>()
        when {
            lower.endsWith("y") && lower[lower.length - 2] !in "aeiou" -> {
                forms.add(lower.dropLast(1) + "ies")
                forms.add(lower.dropLast(1) + "ied")
                forms.add(lower + "ing")
            }
            lower.endsWith("y") -> {
                // today -> todays, today's (not "todayed")
                forms.add(lower + "s")
                forms.add(lower + "'s")
            }
            lower.endsWith("e") -> {
                forms.add(lower + "s")
                forms.add(lower.dropLast(1) + "ing")
            }
            lower.endsWith("s") -> {
                forms.add(lower + "'")
            }
            lower.endsWith("x") || lower.endsWith("ch") || lower.endsWith("sh") -> {
                forms.add(lower + "es")
                forms.add(lower + "ed")
                forms.add(lower + "ing")
            }
            else -> {
                forms.add(lower + "s")
                forms.add(lower + "'s")
            }
        }
        return forms.filter { it != lower }.map { applyCase(word, it) }
    }

    private fun commonPrefixLength(a: String, b: String): Int {
        var i = 0
        while (i < a.length && i < b.length && a[i] == b[i]) i++
        return i
    }

    private val ADJACENCY: Map<Char, Set<Char>> = mapOf(
        'q' to setOf('w', 'a', 's'), 'w' to setOf('q', 'e', 'a', 's', 'd'),
        'e' to setOf('w', 'r', 's', 'd', 'f'), 'r' to setOf('e', 't', 'd', 'f', 'g'),
        't' to setOf('r', 'y', 'f', 'g', 'h'), 'y' to setOf('t', 'u', 'g', 'h', 'j'),
        'u' to setOf('y', 'i', 'h', 'j', 'k'), 'i' to setOf('u', 'o', 'j', 'k', 'l'),
        'o' to setOf('i', 'p', 'k', 'l'), 'p' to setOf('o', 'l'),
        'a' to setOf('q', 'w', 's', 'z', 'x'), 's' to setOf('a', 'w', 'e', 'd', 'z', 'x', 'c'),
        'd' to setOf('s', 'e', 'r', 'f', 'x', 'c', 'v'),
        'f' to setOf('d', 'r', 't', 'g', 'c', 'v', 'b'),
        'g' to setOf('f', 't', 'y', 'h', 'v', 'b', 'n'),
        'h' to setOf('g', 'y', 'u', 'j', 'b', 'n', 'm'),
        'j' to setOf('h', 'u', 'i', 'k', 'n', 'm'),
        'k' to setOf('j', 'i', 'o', 'l', 'm'), 'l' to setOf('k', 'o', 'p'),
        'z' to setOf('a', 's', 'x'), 'x' to setOf('z', 's', 'd', 'c'),
        'c' to setOf('x', 'd', 'f', 'v'), 'v' to setOf('c', 'f', 'g', 'b'),
        'b' to setOf('v', 'g', 'h', 'n'), 'n' to setOf('b', 'h', 'j', 'm'),
        'm' to setOf('n', 'j', 'k')
    )

    private fun applyCase(typed: String, fixed: String): String = when {
        typed.all { it.isUpperCase() } -> fixed.uppercase()
        typed.first().isUpperCase() -> fixed.replaceFirstChar { it.uppercase() }
        else -> fixed
    }

    private fun edits1(word: String): Sequence<String> = sequence {
        // Deletes
        for (i in word.indices) yield(word.removeRange(i, i + 1))
        // Transposes
        for (i in 0 until word.length - 1) {
            yield(word.substring(0, i) + word[i + 1] + word[i] + word.substring(i + 2))
        }
        // Replaces
        for (i in word.indices) {
            for (c in 'a'..'z') {
                if (c != word[i]) yield(word.substring(0, i) + c + word.substring(i + 1))
            }
        }
        // Inserts
        for (i in 0..word.length) {
            for (c in 'a'..'z') {
                yield(word.substring(0, i) + c + word.substring(i))
            }
        }
    }

    private val CONTRACTIONS: Map<String, String> = mapOf(
        "dont" to "don't", "cant" to "can't", "wont" to "won't",
        "isnt" to "isn't", "arent" to "aren't", "wasnt" to "wasn't",
        "werent" to "weren't", "hasnt" to "hasn't", "havent" to "haven't",
        "hadnt" to "hadn't", "doesnt" to "doesn't", "didnt" to "didn't",
        "couldnt" to "couldn't", "wouldnt" to "wouldn't", "shouldnt" to "shouldn't",
        "im" to "I'm", "ive" to "I've", "ill" to "I'll", "id" to "I'd",
        "youre" to "you're", "youve" to "you've", "youll" to "you'll",
        "theyre" to "they're", "theyve" to "they've", "theyll" to "they'll",
        "weve" to "we've", "thats" to "that's", "whats" to "what's",
        "lets" to "let's", "heres" to "here's", "theres" to "there's",
        "i" to "I"
    )

    // Hand-written common-English list, roughly most-frequent first.
    // Ours, not a third-party corpus; extend freely.
    private val WORDS: List<String> = (
        "the of and a to in is you that it he was for on are as with his they i " +
        "at be this have from or one had by word but not what all were we when " +
        "your can said there use an each which she do how their if will up other " +
        "about out many then them these so some her would make like him into time " +
        "has look two more write go see number no way could people my than first " +
        "water been call who oil its now find long down day did get come made may " +
        "part over new sound take only little work know place year live me back " +
        "give most very after thing our just name good sentence man think say " +
        "great where help through much before line right too mean old any same " +
        "tell boy follow came want show also around form three small set put end " +
        "does another well large must big even such because turn here why ask " +
        "went men read need land different home us move try kind hand picture " +
        "again change off play spell air away animal house point page letter " +
        "mother answer found study still learn should world high every near add " +
        "food between own below country plant last school father keep tree never " +
        "start city earth eye light thought head under story saw left few while " +
        "along might close something seem next hard open example begin life always " +
        "those both paper together got group often run important children side " +
        "feet car mile night walk white sea began grow took river four carry state " +
        "once book hear stop without second later miss idea enough eat face watch " +
        "far indian really almost let above girl sometimes mountain cut young talk " +
        "soon list song being leave family body music color stand sun question " +
        "fish area mark dog horse birds problem complete room knew since ever " +
        "piece told usually friends easy heard order red door sure become top " +
        "ship across today during short better best however low hours black " +
        "products happened whole measure remember early waves reached listen wind " +
        "rock space covered fast several hold himself toward five step morning " +
        "passed vowel true hundred against pattern numeral table north slowly " +
        "money map busy pulled draw voice seen cold cried plan notice south sing " +
        "war ground fall king town unit figure certain field travel wood fire " +
        "upon done english road half ten fly gave box finally wait correct oh " +
        "quickly person produce fact street inch multiply nothing course stay " +
        "wheel full force blue object decide surface deep moon island foot system " +
        "busy test record boat common gold possible plane stead dry wonder laugh " +
        "thousand ago ran check game shape equate hot miss brought heat snow tire " +
        "bring yes distant fill east paint language among grand ball yet wave " +
        "drop heart present heavy dance engine position arm wide sail material " +
        "size vary settle speak weight general ice matter circle pair include " +
        "divide syllable felt perhaps pick sudden count square reason length " +
        "represent art subject region energy hunt probable bed brother egg ride " +
        "cell believe fraction forest sit race window store summer train sleep " +
        "prove lone leg exercise wall catch mount wish sky board joy winter sat " +
        "written wild instrument kept glass grass cow job edge sign visit past " +
        "soft fun bright gas weather month million bear finish happy hope flower " +
        "clothe strange gone jump baby eight village meet root buy raise solve " +
        "metal whether push seven paragraph third shall held hair describe cook " +
        "floor either result burn hill safe cat century consider type law bit " +
        "coast copy phrase silent tall sand soil roll temperature finger industry " +
        "value fight lie beat excite natural view sense ear else quite broke case " +
        "middle kill son lake moment scale loud spring observe child straight " +
        "consonant nation dictionary milk speed method organ pay age section dress " +
        "cloud surprise quiet stone tiny climb bad oil mouth exact symbol death " +
        "pretty fear woman student corner party supply whose imagine provide " +
        "agree thus capital chair danger fruit rich thick soldier process operate " +
        "practice separate difficult doctor please protect noon whose locate ring " +
        "character insect caught period indicate radio spell atom human history " +
        "effect electric expect crop modern element hit student corner party " +
        "supply bone rail imagine provide agree thus capital chair danger fruit " +
        "rich thick soldier process operate practice separate difficult doctor " +
        "please protect noon locate ring character insect caught period indicate " +
        "radio atom human history effect electric expect crop modern element hit " +
        "thanks thank please sorry hello yes yeah okay ok sure maybe really " +
        "actually probably definitely basically literally hopefully anyway " +
        "tomorrow yesterday tonight morning afternoon evening weekend today " +
        "monday tuesday wednesday thursday friday saturday sunday january " +
        "february march april may june july august september october november " +
        "december phone computer message email text call meeting work home " +
        "school friend friends family mother father sister brother daughter " +
        "son husband wife baby dog cat food water coffee tea lunch dinner " +
        "breakfast money price free cheap expensive buy sell pay cost " +
        "receive believe achieve separate definitely necessary occurred " +
        "accommodate embarrass government environment experience knowledge " +
        "language library particular public really recommend reference " +
        "restaurant schedule secretary success successful surprise tomorrow " +
        "tongue truly until usually vacuum weather weird whether writing " +
        "written address argument beginning business calendar cemetery " +
        "colleague coming committed conscious curiosity definite desperate " +
        "disappear disappoint discipline equipment especially exaggerate " +
        "excellent existence familiar finally foreign forty forward friend " +
        "grammar guarantee guard happened height humorous immediately " +
        "independent interrupt jewel judgment liaison lightning maintenance " +
        "millennium miniature minute misspell neighbour noticeable occasion " +
        "possession preferred prejudice privilege profession pronunciation " +
        "questionnaire queue receive relevant repetition rhythm secretary " +
        "siege similar sincerely speech successful supersede surprise tattoo " +
        "tendency therefore thorough threshold tomorrow twelfth until vacuum " +
        "vegetable vehicle vicious visible weather weight weird welcome " +
        "wonderful written yield zero zone " +
        "able about above abroad absent absorb abstract absurd abuse access " +
        "accident account accurate accuse achieve acid acknowledge acquire " +
        "across action active actor actual adapt addition address adjust " +
        "admire admit adult advance advantage adventure advertise advice " +
        "advise affair afford afraid after again age agency agenda agent ago " +
        "agree ahead aid aim air alarm album alcohol alert alike alive allow " +
        "almost alone aloud alpha already also alter always amazing amount " +
        "analysis ancient anger angle angry animal announce annual another " +
        "answer anxiety apart apartment apologize apparent appeal appear " +
        "apple application apply appointment appreciate approach appropriate " +
        "approve area argue arise armed army around arrange arrest arrive " +
        "arrow article artist ashamed ask asleep aspect assess asset assign " +
        "assist associate assume assure attach attack attempt attend attract " +
        "audience author automatic available average avoid awake award aware " +
        "awful awkward background backward badge bag balance ball ban band " +
        "bank bar bare bargain barrier base basic basket bath battle bay " +
        "beach bean bear beat beautiful become bed beef before behave behind " +
        "being belief bell belong below belt bench benefit beside best bet " +
        "better between beyond bible bid big bill bind bird birth bit bite " +
        "black blade blame blank blast bleed bless blind block blood blow " +
        "blue board boat body boil bold bomb bond bone book boost boot " +
        "border born borrow boss both bother bottle bottom bounce bound " +
        "brain branch brave bread break breath breathe brick bridge brief " +
        "bright bring broad broken brother brow brown brush bubble budget " +
        "build bullet bunch burden burn bury bus bush business busy butter " +
        "button buyer cable cage cake calculate calendar calm camera camp " +
        "cancel cancer candidate cap capital captain capture carbon card " +
        "care career careful carpet carry cart case cash cast castle cat " +
        "catch cattle cause cease ceiling celebrate cell cent center century " +
        "certain chain chair chalk champion chance change channel chaos " +
        "chapter charge charity chart chase cheap check cheese chemical " +
        "chest chicken chief child chip chocolate choice choose church " +
        "cigarette circle citizen civil claim class clean clear clerk clever " +
        "click client climate climb clock close cloth cloud coach coast " +
        "code coffee coin cold collapse colleague collect college color " +
        "column combine come comedy comfort command comment commercial " +
        "common communicate community company compare compete complain " +
        "complete complex compose computer concentrate concept concern " +
        "concert conclude condition conduct conference confidence confirm " +
        "conflict confuse connect conscious consider consist constant " +
        "consult contact contain contemporary content contest context " +
        "continue contract control convenient conversation convert cook " +
        "cool cope copy core corn correct cost cottage cotton couch could " +
        "count county couple course cousin cover crack craft crash crazy " +
        "cream create credit creek crew crime crisis criterion critic crop " +
        "cross crowd crucial cry culture cup cure current curtain curve " +
        "custom cut cycle daily damage dance danger dare dark data date " +
        "daughter dawn dead deal dear death debate debt decade decide " +
        "declare decline decorate decrease deep deer defeat defend define " +
        "degree delay deliver demand democracy demonstrate dense deny " +
        "department depend deposit depth deputy derive describe desert " +
        "design desire desk desperate despite detail detect develop device " +
        "diagram dialogue diamond diary die diet differ difficult dig " +
        "dinner direct dirt dirty disagree discover discuss disease dish " +
        "dismiss display distance distant dive divide doctor document dog " +
        "doll domain donate door dose double doubt down dozen draft drag " +
        "drama draw dream dress drift drink drive drop drown drum dry duck " +
        "due dull dump during dust duty each eager ear early earn earth " +
        "ease easily east easy eat echo edge edit educate effort egg either " +
        "elbow elder elect elegant element elephant else email embrace " +
        "emerge emotion employ empty enable encounter end enemy energy " +
        "engine english enhance enjoy enough ensure enter entire entry " +
        "envelope episode equal equip error escape especially essay " +
        "essential establish estate estimate ethics evaluate even evening " +
        "event every evidence evil exact example exceed exchange excite " +
        "excuse exercise exhibit exist exit expect expense experience " +
        "experiment expert explain explode export expose express extend " +
        "extra extreme eye fabric face factor fail fair faith fall false " +
        "familiar family famous fan fancy far farm fashion fast fat fate " +
        "father fault favorite fear feather feature february fee feed feel " +
        "fellow fence festival fetch fever few fiber fiction field fierce " +
        "fight figure file fill film final finance find fine finger finish " +
        "fire firm first fish fit fitness fix flag flame flash flat flavor " +
        "flee flesh flight float flood floor flow fly focus fog fold folk " +
        "follow food fool foot force foreign forest forget fork form formal " +
        "former fortune forward found frame free freeze frequent fresh " +
        "friend frog from front frost fruit fuel full fun function fund " +
        "funny furniture further future gain galaxy gallery game gap garage " +
        "garden gas gate gather gay gear gender gene general genius genre " +
        "gentle genuine gesture ghost giant gift girl give glad glance " +
        "glass global glove goal goat god gold golf good govern grab " +
        "grace grade grain grant grape graph grasp grass grateful grave " +
        "gray great green greet grief grin grip grocery ground group grow " +
        "growth guarantee guard guess guest guide guilty guitar gun guy " +
        "habit hair half hall hand handle hang happen happy harbor hard " +
        "harm hat hate have hazard head health hear heart heat heaven " +
        "heavy heel height helicopter hell hello helmet help hence hero " +
        "hidden high highway hill hint hire history hit hobby hockey hold " +
        "hole holiday hollow home honest honor hook hope horizon horn " +
        "horrible horse hospital host hotel hour house however huge human " +
        "humor hunt hurry hurt husband ice icon idea ideal identify idle " +
        "ignore ill illegal image imagine immediate immigrant impact " +
        "implement imply import impose improve incentive incident include " +
        "income increase index indicate individual industry infant " +
        "inflation influence inform ingredient initial initially inner " +
        "input inquiry insect inside insight insist inspire install " +
        "instance instead instrument insurance intellectual intend intense " +
        "interact interest internal international internet interpret " +
        "interrupt interview introduce invent invest investigate invite " +
        "involve iron island issue item jacket january jazz jeans jet job " +
        "join joint joke journal journey joy judge juice jump jungle " +
        "junior jury just keep key kick kid kill kind king kiss knee knife " +
        "knock know lab label labor lack ladder lady lake lamp land " +
        "landscape lane language lap large largely laser last late later " +
        "latin laugh laundry law lawsuit layer lazy lead leaf league lean " +
        "learn leather leave lecture left leg legal lemon lend length " +
        "lesson let level liberal library license life lift light like " +
        "limit line link lion liquid list listen literally literature " +
        "little live load loan local locate lock log lonely long look " +
        "loose lose loss lot loud love lower luck luggage lunch luxury " +
        "machine mad magic mail main maintain major make male mall manage " +
        "manner manufacturer many map march margin marine mark market " +
        "marriage married mask mass master match material math matter " +
        "mayor meal mean measure meat mechanism media medical meet member " +
        "memory mental mention menu mere merely mess metal method middle " +
        "might mild mile milk mill mind mine minimum minor minute miracle " +
        "mirror miss missile mission mistake mix mode model modest mom " +
        "moment money monitor month mood moon moral more moreover morning " +
        "most mostly mother motion motor mount mouse mouth move movie " +
        "much multiple muscle museum music must mutual myself mystery " +
        "naked name narrow nasty nation native natural near nearly neck " +
        "need negative negotiate neighbor neither nerve nervous net " +
        "network never new news newspaper next nice night nine no noble " +
        "nobody nod noise nominate none nonetheless nor normal north nose " +
        "notable note nothing notice notion novel now nuclear number nurse " +
        "nut oak object obligation observation observe obtain obvious " +
        "occasion occupation occupy occur ocean odd off offense offer " +
        "office officer often oil ok old olympic on once one onion online " +
        "only onto open operate opinion opponent opportunity oppose option " +
        "or orange order ordinary organic organization origin other others " +
        "ought our ourselves out outcome outside oven over overall owe own " +
        "owner pace pack package page pain paint pair palace pale palm " +
        "pan panel panic pant paper parade parent park part participant " +
        "participate particular partly partner party pass passage passenger " +
        "passion past patch path patient pattern pause pay peace peak " +
        "peanut peer penalty pension people pepper per perceive percent " +
        "perfect perform perhaps period permanent permit person personal " +
        "perspective persuade pet phase phenomenon philosophy phone photo " +
        "phrase physical piano pick picture pie piece pig pile pilot pine " +
        "pink pipe pitch place plain plan plane planet plant plastic plate " +
        "platform play please pleasure plenty plot plus pocket poem poet " +
        "poetry point pole police policy poll pollution pool poor pop " +
        "popular population porch port portion pose position positive " +
        "possess possibility post pot potato potential pound pour poverty " +
        "powder power practical praise pray precisely predict prefer " +
        "pregnant premise premium preparation presence present president " +
        "press pressure pretend pretty prevent price pride priest primarily " +
        "primary prime principal print prior prison privacy private prize " +
        "probably problem procedure proceed process produce profession " +
        "professor profile profit program progress project promise proof " +
        "proper property proposal prospect protect proud prove provide " +
        "psychology public publication publish pull punishment purchase " +
        "pure purple purpose pursue push put qualify quality quarter queen " +
        "question quick quiet quit quite quote race radical radio rail " +
        "rain raise range rank rapid rare rate rather ratio raw reach " +
        "react read ready real realm reason recall receive recent recipe " +
        "recognition recognize recommend record recover red reduce refer " +
        "reflect reform refrigerator refuse regard region register regular " +
        "regulate reinforce reject relate relation relative relax release " +
        "relevant relief rely remain remark remember remind remote remove " +
        "render rent repair repeat replace reply report represent republic " +
        "request require rescue research resemble reservation resident " +
        "resist resolution resolve resort resource respect respond " +
        "responsibility rest restaurant restore restriction result retain " +
        "retire return reveal revenue review revolution reward rhythm rib " +
        "rice rich rid ride rifle right rigid ring riot rise risk rival " +
        "river road roast robot rock rocket role roll roof room root rope " +
        "rough round route routine row rub rude rule rumor run rural rush " +
        "sad safe sail salad salary sale salt same sample sanction sand " +
        "satisfy sauce save say scale scandal scared scenario scene " +
        "schedule scheme scholar school science scope score scratch scream " +
        "screen script sea search season seat second secret section sector " +
        "secure see seed seek seem segment seize select self sell senator " +
        "send senior sense sensitive sentence separate sequence series " +
        "serious serve session set settle seven several severe sex shade " +
        "shadow shake shall shame shape share sharp she sheep sheet shelf " +
        "shell shelter shift shine ship shirt shock shoe shoot shop short " +
        "shot should shoulder shout show shower shut sick side sigh sight " +
        "sign signal significance significant silence silent silk silly " +
        "silver similar simple simply sin since sing singer single sink sir " +
        "sister sit site situation six size ski skill skin slave sleep " +
        "slice slide slight slim slip slope slow small smart smell smile " +
        "smoke smooth snake snap snow so soccer social society sock soda " +
        "soft software soil solar soldier solid solution solve some son " +
        "song soon sophisticated sorry sort soul sound soup source south " +
        "space spare speak special species specific speech speed spend " +
        "sphere spill spin spirit split spokesman sponsor spoon sport spot " +
        "spread spring square squeeze stability stable staff stage stair " +
        "stake stand standard star stare start state statement station " +
        "statistics status stay steady steal steel steep stem step stick " +
        "still stir stock stomach stone stop storage store storm story " +
        "straight strain strange strategic strategy stream street strength " +
        "stress stretch strict strike string strip stroke strong structure " +
        "student studio study stuff stupid style subject submit substance " +
        "succeed such sudden suffer sugar suggest suicide suit summer " +
        "summit super supply support suppose supreme sure surface surgery " +
        "surprise surround survey survive suspect sustain swear sweat sweep " +
        "sweet swim swing switch symbol symptom system table tactic tail " +
        "take tale talent talk tank tap tape target task taste tax tea " +
        "teach team tear technical technique technology teen telephone " +
        "telescope tell temperature temporary ten tend tennis tension tent " +
        "term terrible territory test text than thank theater their theme " +
        "theory therapy there therefore thick thief thin thing think third " +
        "thorough those though thought thousand threat three throat through " +
        "throw thus ticket tide tie tight till timber time tin tiny tip " +
        "tire title to tobacco today toe together tomato tomorrow ton tone " +
        "tongue tonight too tool tooth top topic toss total touch tough " +
        "tour toward towel tower town toy trace track trade tradition " +
        "traffic trail train transfer transform translate transport travel " +
        "tray tread treasure treat treaty tree trend trial tribe trick " +
        "trigger trim trip troop trouble truck true truly trunk trust " +
        "truth try tube tune tunnel turn tutor twelve twenty twice twin " +
        "two type typical ugly ultimate unable uncle under undergo uniform " +
        "union unique unit united universe university unknown unless unlike " +
        "unlikely until unusual up upon upper urban urge us use used useful " +
        "user usual utility vacation valley valuable value van variety " +
        "various vary vast vegetable vehicle venture version versus very " +
        "vessel veteran via victim victory video view village violate " +
        "violence violent virtually virus visible vision visit visual " +
        "vital voice volume volunteer vote voter vulnerable wage wait wake " +
        "walk wall wander want war warm warn wash waste watch water wave " +
        "way weak wealth weapon wear weather weave wedding week weekend " +
        "weigh welcome welfare well west wet what whatever wheel when " +
        "whereas whether which while whisper white who whole whom whose " +
        "why wide wife wild will win wind window wine wing winner winter " +
        "wipe wire wisdom wise wish with withdraw within without witness " +
        "woman wonder wood wooden word work worker world worried worry " +
        "worth would wound wrap wrist write wrong yard yeah year yell " +
        "yellow yes yesterday yet yield you young your yours yourself " +
        "youth zone"
        ).split(" ").filter { it.isNotBlank() }.distinct()

    private val WORD_SET: Set<String> = WORDS.toSet()
    private val WORD_RANK: Map<String, Int> =
        WORDS.withIndex().associate { (i, w) -> w to i }
}
