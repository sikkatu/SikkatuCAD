// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

/**
 * The words of the core's errors for the person at the screen. An agent reads the English text of the API and gets it
 * unchanged; the screen shows Russian or Chinese when that is the language of the app.
 *
 * How: the error of a call reaches the app as `code=<code> msg=<English text>`. A rule below names the English text as
 * the core writes it (`rust`; each `{...}` is a placeholder that stands for the value the core puts there) and says it
 * in Russian and in Chinese (`{1}`, `{2}` ... are those values in order). What no rule knows still gets its code said in
 * the language of the app, with the English text after it, so that nothing is shown in one language only.
 *
 * The rules are tied to the core by a test on the Rust side (`tests/messages_sync.rs`): when the text of a message in
 * Rust changes, the test fails until the rule here is changed with it. Add a rule here for every message a person can
 * reach from the screens of the app. The file is plain Kotlin (no Android classes), so a JVM test runs it.
 */
object CoreMessages {
    class Rule(val rust: String, val ru: String, val zh: String) {
        private val holes = Regex("""\{[^{}]*\}""")

        /** Number of placeholders in [rust]. */
        val groups: Int = holes.findAll(rust).count()

        /** Matches the whole English text and captures the placeholders. */
        val regex: Regex by lazy {
            val parts = rust.split(holes)
            Regex(parts.joinToString("(.+?)") { Regex.escape(it) }, RegexOption.DOT_MATCHES_ALL)
        }
    }

    private val envelope = Regex("""^code=(\S*) msg=(.*)$""", RegexOption.DOT_MATCHES_ALL)

    /** The text of an error for the screen. [lang] is a language code: `ru` or `zh` translate, anything else keeps English. */
    fun text(raw: String, lang: String): String {
        val m = envelope.find(raw) ?: return raw.substringAfter("msg=")
        val code = m.groupValues[1]
        val msg = m.groupValues[2]
        if (lang != "ru" && lang != "zh") return msg
        for (r in RULES) {
            val hit = r.regex.matchEntire(msg) ?: continue
            return fill(if (lang == "ru") r.ru else r.zh, hit.groupValues.drop(1))
        }
        val lead = LEADS[code]?.let { if (lang == "ru") it.first else it.second } ?: return msg
        return if (lang == "ru") "$lead: $msg" else "$lead：$msg"
    }

    /** The text of a finding of `model_check` (C16) for the screen. */
    fun finding(msg: String, lang: String): String = text("code=finding msg=$msg", lang)

    private fun fill(template: String, values: List<String>): String =
        Regex("""\{(\d+)\}""").replace(template) { values.getOrElse(it.groupValues[1].toInt() - 1) { "" } }

    /** What each code of the API says, in Russian and in Chinese. */
    val LEADS: Map<String, Pair<String, String>> = mapOf(
        "bad_args" to ("Запрос не принят" to "请求未被接受"),
        "not_supported_for_format" to ("Не подходит для этого файла или элемента" to "不适用于此文件或构件"),
        "edit_failed" to ("Правка не выполнена" to "编辑未执行"),
        "not_found" to ("Не найдено" to "未找到"),
        "io" to ("Ошибка чтения или записи" to "读写出错"),
        "model_broken" to ("Модель повреждена или не читается" to "模型已损坏或无法读取"),
        "no_session" to ("Файл не открыт в движке, откройте его заново" to "文件未在引擎中打开，请重新打开"),
        "internal" to ("Внутренняя ошибка" to "内部错误"),
        "already_exists" to ("Уже существует" to "已存在"),
        "save_mismatch" to ("Файл записан, но читается иначе" to "文件已写入，但读回结果不一致"),
        "lossy_save" to ("Сохранение исказило бы файл" to "保存会损坏文件"),
    )

    val RULES: List<Rule> = listOf(
        // C16: the findings of model_check
        Rule("two walls cross each other in their middles",
            "Две стены пересекаются серединами",
            "两面墙在中部相交"),
        Rule("a wall goes on from another with a kink of {kink:.1}°, its far end {:.0} mm off the line",
            "Стена продолжает соседнюю с изломом {1}°, её дальний конец в {2} мм от линии",
            "墙体延续相邻墙时有 {1}° 的折角，其远端偏离直线 {2} 毫米"),
        Rule("the end of a wall stops {:.0} mm short of another wall",
            "Конец стены не доходит до соседней стены на {1} мм",
            "墙端距相邻墙还差 {1} 毫米"),
        Rule("two openings of one wall or slab overlap",
            "Два проёма одной стены или плиты перекрываются",
            "同一墙或楼板上的两个洞口重叠"),
        Rule("{} and {} overlap by {:.0} mm",
            "{1} и {2} пересекаются на {3} мм",
            "{1} 与 {2} 重叠 {3} 毫米"),
        Rule("two {} with the same body at the same place",
            "Два элемента {1} с одинаковым телом на одном месте",
            "同一位置有两个形体相同的 {1}"),
        Rule("the storey {} contains no element",
            "На этаже {1} нет ни одного элемента",
            "楼层 {1} 中没有任何构件"),
        Rule("a derived element names {} that the model does not have",
            "Производный элемент ссылается на {1}, которого нет в модели",
            "派生构件引用了模型中不存在的 {1}"),
        Rule("a run passes {} without an opening",
            "Трасса проходит {1} без отверстия",
            "管线穿过 {1} 但没有洞口"),
        // C13.3, C15.2
        Rule("the palette file has {} problems: {first}",
            "В файле палитры ошибок: {1}. {2}",
            "构件库文件有 {1} 处问题：{2}"),
        Rule("the palette file is not JSON: {e}",
            "Файл палитры не является JSON: {1}",
            "构件库文件不是 JSON：{1}"),
        Rule("this model is IFC2X3: the way a door opens lives in its style (IfcDoorStyle), which SikkatuCAD does not write; add the door without \"kind\"",
            "Модель в IFC2X3: открывание двери там хранится в её стиле (IfcDoorStyle), его SikkatuCAD не пишет; добавьте дверь без вида открывания",
            "此模型为 IFC2X3：门的开启方式保存在门样式（IfcDoorStyle）中，SikkatuCAD 不写入该样式；请不选开启方式添加门"),
        Rule("the target of an opening must be a wall (IfcWall), not {got}",
            "Дверь, окно или проём можно добавить только в стену (IfcWall), а выбрано: {1}",
            "门、窗或洞口只能加在墙（IfcWall）上，当前选中的是：{1}"),
        Rule("delete works on elements (products), not on {got}",
            "Удалять можно только элементы модели (изделия), а выбрано: {1}",
            "只能删除模型构件（产品），当前选中的是：{1}"),
        Rule("delete is for elements: spatial structure (site, building, storey, space) and the project are not deleted",
            "Участок, здание, этаж, помещение и проект удалять нельзя: удаляются только элементы",
            "不能删除场地、建筑、楼层、空间和项目，只能删除构件"),
        Rule("delete would remove more than 200000 entities: refused",
            "Удаление затронуло бы слишком много объектов, оно отклонено",
            "删除会影响过多对象，已拒绝"),
        Rule("the element is already on this storey",
            "Элемент уже находится на этом этаже",
            "该构件已在此楼层"),
        Rule("the element already has this type",
            "У элемента уже этот тип",
            "该构件已是此类型"),
        Rule("only building elements can be moved to another storey",
            "На другой этаж можно перенести только строительные элементы",
            "只能把建筑构件移到其他楼层"),
        Rule("only objects (elements) have a type",
            "Тип есть только у элементов",
            "只有构件才有类型"),
        Rule("storey_guid must name an IfcBuildingStorey",
            "Нужно указать этаж (IfcBuildingStorey)",
            "需要指定楼层（IfcBuildingStorey）"),
        Rule("type_guid must name an IfcTypeObject (a wall type, a door type ...)",
            "Нужно указать тип (IfcTypeObject), например тип стены или двери",
            "需要指定类型（IfcTypeObject），例如墙或门的类型"),
        Rule("move needs a non-zero dx, dy or dz (metres)",
            "Для сдвига нужно число, не равное нулю, хотя бы по одной оси",
            "平移需要至少一个轴上的非零数值"),
        Rule("move needs a non-zero dx, dy or dz (drawing units)",
            "Для сдвига нужно число, не равное нулю, хотя бы по одной оси",
            "平移需要至少一个轴上的非零数值"),
        Rule("rotate needs \"deg\" (counter-clockwise seen from above)",
            "Для поворота нужен угол в градусах",
            "旋转需要输入角度（度）"),
        Rule("rotate needs \"deg\" (counter-clockwise)",
            "Для поворота нужен угол в градусах",
            "旋转需要输入角度（度）"),
        Rule("scale factors must be positive (\"factor\", or \"sx\", \"sy\", \"sz\")",
            "Коэффициент масштаба должен быть больше нуля",
            "缩放系数必须大于零"),
        Rule("only products (walls, doors ...) have a placement to move",
            "Двигать можно только изделия: стены, двери и тому подобное",
            "只能移动产品，例如墙、门等"),
        Rule("slide needs a non-zero \"along\"",
            "Для сдвига вдоль стены нужно число, не равное нулю",
            "沿墙滑动需要非零数值"),
        Rule("slide needs \"along\" (metres along the axis of the wall)",
            "Укажите, на сколько сдвинуть вдоль стены, в метрах",
            "请填写沿墙滑动的距离（米）"),
        Rule("move_normal needs a non-zero \"by\"",
            "Для сдвига стены поперёк нужно число, не равное нулю",
            "垂直移动墙体需要非零数值"),
        Rule("move_normal needs \"by\" (metres across the axis; positive = to the left)",
            "Укажите, на сколько сдвинуть стену поперёк, в метрах (плюс — влево)",
            "请填写墙体垂直移动的距离（米，正数为向左）"),
        Rule("resize_opening needs \"width\", \"height\" or \"sill\" (metres)",
            "Укажите ширину, высоту или высоту подоконника проёма, в метрах",
            "请至少填写洞口的宽度、高度或窗台高度（米）"),
        Rule("the opening already has this width, height and sill",
            "У проёма уже такие ширина, высота и подоконник",
            "洞口已是此宽度、高度和窗台高度"),
        Rule("the opening would overlap the opening {who} of the same wall",
            "Проём перекрыл бы проём {1} той же стены",
            "洞口将与同一面墙上的洞口 {1} 重叠"),
        Rule("\"sill\" must not be negative",
            "Высота подоконника не может быть отрицательной",
            "窗台高度不能为负"),
        Rule("\"height\" and \"width\" must be greater than zero",
            "Высота и ширина должны быть больше нуля",
            "高度和宽度必须大于零"),
        Rule("\"{key}\" must be greater than zero",
            "Значение «{1}» должно быть больше нуля",
            "“{1}”必须大于零"),
        Rule("a wall needs a start and an end that differ",
            "У стены начало и конец не должны совпадать",
            "墙的起点和终点不能重合"),
        Rule("a beam needs a start and an end that differ",
            "У балки начало и конец не должны совпадать",
            "梁的起点和终点不能重合"),
        Rule("the corners enclose no area",
            "Углы не ограничивают площадь",
            "这些角点围不成面积"),
        Rule("a direction is zero",
            "Направление нулевое",
            "方向为零"),
        Rule("no entity with handle {target_text}",
            "Объект {1} не найден в чертеже",
            "图纸中找不到对象 {1}"),
        Rule("no entity with guid {text}",
            "Элемент {1} не найден в модели",
            "模型中找不到构件 {1}"),
        Rule("GlobalId cannot be changed (it is the identity of the element)",
            "GlobalId изменить нельзя: это идентификатор элемента",
            "GlobalId 不能修改：它是构件的标识"),
        Rule("{name} is required: it cannot be null",
            "«{1}» обязательно, пустым оно быть не может",
            "“{1}”为必填项，不能为空"),
        Rule("{name} is a list: set_attr writes single values only",
            "«{1}» — список: здесь можно записать только одно значение",
            "“{1}”是列表：这里只能写入单个值"),
        Rule("{name} takes text",
            "«{1}» принимает текст",
            "“{1}”应填文本"),
        Rule("{name} takes a whole number",
            "«{1}» принимает целое число",
            "“{1}”应填整数"),
        Rule("{name} takes a number",
            "«{1}» принимает число",
            "“{1}”应填数字"),
        Rule("{name} takes true or false",
            "«{1}» принимает true или false",
            "“{1}”应填 true 或 false"),
        Rule("{name} takes one of: {}",
            "«{1}» принимает одно из значений: {2}",
            "“{1}”可选值：{2}"),
        Rule("{s} is not a value of {name}: {}",
            "«{1}» не является значением «{2}»; допустимо: {3}",
            "“{1}”不是“{2}”的有效值；可选：{3}"),
        Rule("value must be true or false for IfcBoolean",
            "Значение должно быть true или false",
            "值必须为 true 或 false"),
        Rule("value must be true or false for IfcLogical",
            "Значение должно быть true или false",
            "值必须为 true 或 false"),
        Rule("value must be a whole number for IfcInteger",
            "Значение должно быть целым числом",
            "值必须为整数"),
        Rule("value must be a number for {t}",
            "Значение должно быть числом ({1})",
            "值必须为数字（{1}）"),
        Rule("value must be text for {ty}",
            "Значение должно быть текстом ({1})",
            "值必须为文本（{1}）"),
        Rule("value must be a whole number for {ty} (above zero for IfcPositiveInteger)",
            "Значение должно быть целым числом ({1}; для IfcPositiveInteger — больше нуля)",
            "值必须为整数（{1}；IfcPositiveInteger 须大于零）"),
        Rule("set_prop cannot write a value of {ty}: it is not a single number or text",
            "Значение типа {1} нельзя ввести: это не одно число и не текст",
            "无法写入 {1} 类型的值：它不是单个数字或文本"),
        // what the library says of a property comes wrapped in this (before the rules below, which could match it too)
        Rule("set_prop {pset}.{name}: {e}",
            "Свойство {1}.{2} не записано: {3}",
            "属性 {1}.{2} 未写入：{3}"),
        // the values of standard sets (Pset_*, Qto_*), written by the core itself
        Rule("{set}.{name}: in a standard set (Pset_*, Qto_*) only a value that the element already has in a set of its own can be changed or removed; a new one needs the template catalog, which the app does not have",
            "{1}.{2}: в стандартном наборе (Pset_*, Qto_*) можно изменить или удалить только значение, которое у элемента уже есть в его собственном наборе; для нового нужен каталог шаблонов, которого в приложении нет",
            "{1}.{2}：在标准属性集（Pset_*、Qto_*）中只能修改或删除构件自身属性集中已有的值；新增需要模板目录，而本应用不含该目录"),
        Rule("{set} is shared with other elements ({objects} uses): a change of it here would change them too",
            "Набор {1} общий с другими элементами (использований: {2}): изменение здесь изменило бы и их",
            "属性集 {1} 与其他构件共用（{2} 处使用）：在此修改会同时改变它们"),
        Rule("{name} is the only property of {set}: a set cannot be left empty",
            "{1} — единственное свойство набора {2}: набор не может остаться пустым",
            "{1} 是属性集 {2} 中唯一的属性：属性集不能为空"),
        Rule("{set}.{name} holds an {measure}, not an {asked}",
            "{1}.{2} хранит {3}, а не {4}",
            "{1}.{2} 存放的是 {3}，而不是 {4}"),
        Rule("{set}.{name} is not a single value ({type_name}): only single values and quantities are written here",
            "{1}.{2} — не одно значение ({3}): здесь записываются только одиночные значения и количества",
            "{1}.{2} 不是单个值（{3}）：此处只写入单个值和数量"),
        // stage C10: elements of any class, ports, systems, runs
        Rule("this action needs an IFC4 model (ports, systems and the new shapes came with IFC4); the file is IFC2X3",
            "Это действие требует модели IFC4 (порты, системы и новые формы появились в IFC4), а файл — IFC2X3",
            "此操作需要IFC4模型（端口、系统和新形体自IFC4起才有），该文件为IFC2X3"),
        Rule("the run turns back on itself at point {j}",
            "Трасса поворачивает назад в точке {1}",
            "路线在第{1}点处折返"),
        Rule("a run needs two points at least, apart from each other",
            "Для трассы нужны хотя бы две несовпадающие точки",
            "路线至少需要两个不重合的点"),
        Rule("a port is connected to a port of another element",
            "Порт соединяется с портом другого элемента",
            "端口只能与其他构件的端口连接"),
        Rule("the port is not connected",
            "Порт ни с чем не соединён",
            "该端口未连接"),
        Rule("the target must be a system (IfcSystem, made by add_system)",
            "Нужно выбрать систему (IfcSystem)",
            "目标必须是系统（IfcSystem）"),
        // stage C18.1: where a new door, window or opening fits
        Rule("the opening at {at_s} m would span {a0}..{a1} m along the wall, the wall is {len} m long; the nearest place is at {best} m",
            "Проём с центром на {1} м занял бы {2}–{3} м по оси стены, а длина стены {4} м; ближайшее место — {5} м от начала оси",
            "中心位于{1}米的洞口将占据墙轴线{2}至{3}米，而墙长{4}米；最近的可放位置距轴线起点{5}米"),
        Rule("the opening at {at_s} m would span {a0}..{a1} m along the wall, the wall is {len} m long; no place along the wall fits it",
            "Проём с центром на {1} м занял бы {2}–{3} м по оси стены, а длина стены {4} м; места для него на этой стене нет",
            "中心位于{1}米的洞口将占据墙轴线{2}至{3}米，而墙长{4}米；这面墙上没有能放下它的位置"),
        Rule("the wall is {len} m long, the opening {w} m wide does not fit in it",
            "Длина стены {1} м, проём шириной {2} м в неё не помещается",
            "墙长{1}米，放不下宽{2}米的洞口"),
        Rule("the wall is {hi} m high here, the opening would reach {need} m, {short_s} m too high; at most {max_s} m high fits here, the nearest place where it fits is at {} m",
            "Высота стены здесь {1} м, а проём доходил бы до {2} м, на {3} м выше; здесь помещается высота не больше {4} м, ближайшее место, где проём помещается, — {5} м от начала оси",
            "此处墙高{1}米，洞口将达到{2}米，高出{3}米；此处最多可放{4}米高，最近的可放位置距轴线起点{5}米"),
        Rule("the wall is {hi} m high here, the opening would reach {need} m, {short_s} m too high; at most {max_s} m high fits here",
            "Высота стены здесь {1} м, а проём доходил бы до {2} м, на {3} м выше; здесь помещается высота не больше {4} м",
            "此处墙高{1}米，洞口将达到{2}米，高出{3}米；此处最多可放{4}米高"),
        // stage C12: editing networks
        Rule("the network cannot follow the move: a joint would stay {} m open",
            "Сеть не может пойти за сдвигом: стык остался бы открыт на {1} м",
            "管网无法跟随此移动：会有一处接头断开{1}米"),
        Rule("the move would turn the segment {} inside out ({} m)",
            "Сдвиг вывернул бы участок {1} наизнанку ({2} м)",
            "此移动会使管段{1}翻转（{2}米）"),
        Rule("the ports belong to different systems ({} and {}): they are not connected",
            "Порты относятся к разным системам ({1} и {2}): они не соединены",
            "端口属于不同的系统（{1}和{2}）：未连接"),
        Rule("a {} port does not connect to a {} port",
            "Порт «{1}» не соединяется с портом «{2}»",
            "“{1}”端口不能与“{2}”端口连接"),
        Rule("both ports are {} (flow): one must give and the other take",
            "Оба порта — {1} (направление потока): один должен отдавать, другой принимать",
            "两个端口都是{1}（流向）：必须一个流出、一个流入"),
        Rule("the tee would be {at_s} m from the end of the segment, closer than its leg of {leg_s} m: connect to the port at that end instead",
            "Тройник оказался бы в {1} м от конца участка, ближе длины своей ножки {2} м: подключитесь к порту на этом конце",
            "三通距管段末端仅{1}米，小于其支腿长度{2}米：请改为连接该端的端口"),
    )
}
