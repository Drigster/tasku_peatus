## Tabs and page titles

nearby = Рядом
favourites = Избранное
search = Поиск
# "Объявления" doesn't fit in the tab on narrow phones.
notices = Новости
more = Ещё
timetable = Расписание
announcements = Объявления
settings = Настройки
about = О приложении
about-description = Ближайшие отправления общественного транспорта с остановок рядом с вами в Таллинне.
about-disclaimer = Tasku Peatus не является официальным приложением города Таллинна. Отправления могут отличаться от реального времени.
about-promise = Без рекламы, слежки и аккаунта.
about-version = Версия { $version }
data = Данные
privacy = Конфиденциальность
source-code = Исходный код
about-author = Автор: { $author }
about-privacy = Ваше местоположение остаётся на устройстве. Приложение передаёт на transport.tallinn.ee только остановки, отправления с которых оно показывает.
about-privacy-updates = Ваше местоположение остаётся на устройстве. Приложение передаёт на transport.tallinn.ee только остановки, отправления с которых оно показывает, и проверяет обновления на GitHub.
about-data = Расписания, отправления в реальном времени и объявления берутся с { $source }.
about-source = Исходный код доступен на { $source }.
about-licences = Лицензии открытого ПО
licences = Лицензии
licences-intro = Tasku Peatus создан с помощью этих библиотек с открытым исходным кодом. Нажмите на лицензию, чтобы прочитать её.
whats-new = Что нового
updated-to = Обновлено до версии { $version }
updated-details = Посмотрите, что изменилось в этой версии.
this-version = Эта версия
unreleased = Не выпущено
changes-in-english = Список изменений на английском языке.
added = Добавлено
changed = Изменено
fixed = Исправлено
removed = Удалено
custom-location = Координаты
logs = Журнал

## Departures

no-departures = Нет отправлений
now = сейчас
seconds = { $count ->
    [one] секунда
    [few] секунды
   *[other] секунд
}
minutes = { $count ->
    [one] минута
    [few] минуты
   *[other] минут
}
hours = { $count ->
    [one] час
    [few] часа
   *[other] часов
}
in-seconds = { $count ->
    [one] через { $count } секунду
    [few] через { $count } секунды
   *[other] через { $count } секунд
}
in-minutes = { $count ->
    [one] через { $count } минуту
    [few] через { $count } минуты
   *[other] через { $count } минут
}
in-hours = { $count ->
    [one] через { $count } час
    [few] через { $count } часа
   *[other] через { $count } часов
}
ends-here = Конечная
no-trip = Нет расписания для этого рейса
trip-failed = Не удалось загрузить этот рейс
loading = Загрузка…

## Nearby and favourites

location-disabled = Геолокация выключена
waiting-for-location = Ожидание геолокации
location-error = Ошибка: { $error }
timetables-failed = Не удалось загрузить расписание. Проверьте подключение к интернету.
no-stops-within = В радиусе { $distance } нет остановок
find-closest = Найти ближайшую
searching-within = Ищем в радиусе { $distance }…
closest-stops = В радиусе { $nearby } нет остановок. Показаны ближайшие в радиусе { $distance }.
no-favourites = В избранном пока пусто. Чтобы добавить остановку, нажмите ☆ рядом с её названием.
favourites-missing = Ваших избранных остановок больше нет в расписании. Добавьте их заново через поиск.

## Search

search-hint = Поиск по названию или номеру остановки
search-placeholder = Остановка или номер
no-stops-found = Остановки не найдены

## Notices

notices-failed = Не удалось загрузить объявления.
try-again = Повторить
no-notices = Сейчас объявлений нет.
no-current-notices = Действующих объявлений нет.
earlier-notices = Ранее
disruption = Сбой в движении
announcement = Объявление
new-notice = Новое
period-from = С { $date }
period-until = До { $date }

## Prompts

offline = Нет подключения к интернету
offline-details = Показаны сохранённые расписания и объявления. Отправления в реальном времени появятся, когда связь восстановится.
offline-short = Нет сети · сохранённые данные
outdated = Расписание может быть устаревшим
outdated-details = Не удалось проверить, обновилось ли расписание. Показано сохранённое, время отправлений могло измениться.
hide = Скрыть
later = Позже
download = Скачать
new-data = Доступны новые данные расписания
new-data-details = Чтобы получить их сейчас, скачайте расписания заново. Можно пока пользоваться сохранёнными: данные добавятся со следующим обновлением.
download-again = Нужно заново скачать расписания
download-again-details = Сохранённые расписания нельзя обновить для новой версии приложения. Скачайте их заново, чтобы видеть отправления.
update-available = Доступно обновление
update-details = Вышла версия { $new }, у вас { $current }. Скачайте её на странице выпуска.
view-release = Открыть
update-details-install = Вышла версия { $new }, у вас { $current }.
update = Обновить
update-downloading = Загрузка версии { $new }… { $percent }%
update-confirm = Подтвердите установку в окне Android, чтобы получить версию { $new }.
update-installing = Установка версии { $new }… Когда она закончится, приложение закроется, поэтому откройте его снова.
install = Установить
update-download-failed = Не удалось скачать обновление. Проверьте подключение и попробуйте ещё раз.
update-install-failed = Android не смог установить обновление.
log-copied = Журнал скопирован
log-copied-details = В нём есть ваше местоположение и остановки рядом, поэтому будьте осторожны, когда делитесь им.
ok = ОК

## Settings

general = Общие
departures = Отправления
updates = Обновления
language = Язык
system-language = Как в системе
start-page = Начальная страница
nearby-distance = Радиус поиска
meters = { $count } м
kilometers = { $whole }{ $tenth ->
        [0] {""}
       *[other] ,{ $tenth }
    } км
transport = Транспорт
all-transport = Весь
buses = Автобусы
trams = Трамваи
trolleybuses = Троллейбусы
live-times = Время отправления
minutes-left = 5 мин
clock-time = 12:45
check-updates = Проверять обновления
timetables = Расписания
downloading = Скачивание…
download-failed = Не удалось скачать

## Developer settings

developer = Параметры разработчика
developer-mode = Режим разработчика
permissions = Разрешения
location = Местоположение
precise = Точное
approximate = Приблизительное
install-updates = Установка обновлений
allowed = Разрешено
not-allowed = Запрещено
taps-left = { $count ->
    [one] Ещё { $count } нажатие до режима разработчика
    [few] Ещё { $count } нажатия до режима разработчика
   *[other] Ещё { $count } нажатий до режима разработчика
}
detailed-log = Подробный журнал
stop-ids = ID остановок
fixed-location = Спуф геолокации
fixed-location-off = Выкл.
far-from-stops = { $place } (нет остановок)
custom-place = Другое
latitude = Широта
longitude = Долгота
paste-hint = Можно вставить сразу обе координаты, широта первая.
use-location = Использовать это место
saved-logs = Сохранённые журналы
this-session = Текущий сеанс
kilobytes = { $count } КБ
log-failed = Не удалось прочитать журнал: { $error }
log-empty = Журнал пуст

## Dates

today-at = Сегодня, { $time }
day-at = { $day } { $month }, { $time }
day-of-year = { $day } { $month } { $year }
month = { $number ->
    [1] янв.
    [2] февр.
    [3] мар.
    [4] апр.
    [5] мая
    [6] июн.
    [7] июл.
    [8] авг.
    [9] сент.
    [10] окт.
    [11] нояб.
   *[12] дек.
}
