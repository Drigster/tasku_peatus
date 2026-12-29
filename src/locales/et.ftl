## Tabs and page titles

nearby = Lähedal
favourites = Lemmikud
search = Otsing
notices = Teated
more = Veel
timetable = Sõiduplaan
announcements = Teated
settings = Seaded
about = Teave
about-description = Lähimate peatuste eelseisvad ühistranspordi väljumised Tallinnas.
about-disclaimer = Tasku Peatus ei ole Tallinna linna ametlik rakendus. Väljumised võivad tegelikest aegadest erineda.
about-promise = Reklaamideta, jälgimiseta ja kontota.
about-version = Versioon { $version }
data = Andmed
privacy = Privaatsus
source-code = Lähtekood
about-author = Autor: { $author }
about-privacy = Sinu asukoht jääb sinu seadmesse. Rakendus saadab lehele transport.tallinn.ee ainult peatused, mille väljumisi see näitab.
about-privacy-updates = Sinu asukoht jääb sinu seadmesse. Rakendus saadab lehele transport.tallinn.ee ainult peatused, mille väljumisi see näitab, ja otsib GitHubist uuendusi.
about-data = Sõiduplaanid, reaalajas väljumised ja teated pärinevad lehelt { $source }.
about-source = Lähtekood on saadaval { $source }is.
about-licences = Avatud lähtekoodiga litsentsid
licences = Litsentsid
licences-intro = Tasku Peatus on tehtud nende avatud lähtekoodiga teekide abil. Puuduta litsentsi, et seda lugeda.
whats-new = Mis on uut
updated-to = Uuendatud versioonile { $version }
updated-details = Vaata, mis selles versioonis muutus.
this-version = See versioon
unreleased = Avaldamata
changes-in-english = Muudatuste loetelu on inglise keeles.
added = Lisatud
changed = Muudetud
fixed = Parandatud
removed = Eemaldatud
custom-location = Kohandatud asukoht
logs = Logi

## Departures

no-departures = Väljumisi pole
now = kohe
seconds = { $count ->
    [one] sekund
   *[other] sekundit
}
minutes = { $count ->
    [one] minut
   *[other] minutit
}
hours = { $count ->
    [one] tund
   *[other] tundi
}
in-seconds = { $count } sekundi pärast
in-minutes = { $count } minuti pärast
in-hours = { $count } tunni pärast
ends-here = Lõpp-peatus
no-trip = Selle väljumise sõiduplaan puudub
trip-failed = Seda reisi ei saanud laadida
loading = Laadimine…

## Nearby and favourites

location-disabled = Asukoht on välja lülitatud
waiting-for-location = Asukoha ootamine
location-error = Viga: { $error }
timetables-failed = Sõiduplaane ei saanud laadida. Kontrolli internetiühendust.
no-stops-within = { $distance } raadiuses peatusi pole
find-closest = Leia lähim
searching-within = Otsin { $distance } raadiuses…
closest-stops = { $nearby } raadiuses peatusi pole. Näitan lähimaid, kuni { $distance }.
no-favourites = Lemmikuid veel pole. Lisamiseks puuduta peatuse juures märki ☆.
favourites-missing = Sinu lemmikpeatusi pole enam sõiduplaanis. Lisa need otsingu kaudu uuesti.

## Search

search-hint = Otsi peatuse nime või numbri järgi
search-placeholder = Peatuse nimi või number
no-stops-found = Peatusi ei leitud

## Notices

notices-failed = Teateid ei saanud laadida.
try-again = Proovi uuesti
no-notices = Praegu teateid pole.
no-current-notices = Kehtivaid teateid pole.
earlier-notices = Varasemad
disruption = Liiklushäire
announcement = Teade
new-notice = Uus
period-from = Alates { $date }
period-until = Kuni { $date }

## Prompts

offline = Internetiühendus puudub
offline-details = Näidatakse salvestatud sõiduplaane ja teateid. Reaalajas väljumised ilmuvad, kui ühendus taastub.
offline-short = Ühenduseta · salvestatud andmed
outdated = Sõiduplaan võib olla aegunud
outdated-details = Sõiduplaani uuendusi ei saanud kontrollida. Näitan salvestatud sõiduplaani, plaanilised ajad võivad erineda.
hide = Peida
later = Hiljem
download = Laadi alla
new-data = Saadaval on uued sõiduplaaniandmed
new-data-details = Nende saamiseks laadi sõiduplaanid uuesti alla või kasuta esialgu salvestatuid. Andmed lisatakse järgmise sõiduplaani uuendusega.
download-again = Sõiduplaanid tuleb uuesti alla laadida
download-again-details = Salvestatud sõiduplaane ei saa selle rakenduse versiooni jaoks uuendada. Väljumiste nägemiseks laadi need uuesti alla.
update-available = Uuendus on saadaval
update-details = Ilmunud on versioon { $new }, sinul on { $current }. Laadi see alla väljalaske lehelt.
view-release = Ava leht
update-details-install = Ilmunud on versioon { $new }, sinul on { $current }.
update = Uuenda
update-downloading = Laadin alla versiooni { $new }… { $percent }%
update-confirm = Versiooni { $new } saamiseks kinnita paigaldus Androidi aknas.
update-installing = Paigaldan versiooni { $new }… Rakendus suletakse, kui see on valmis, nii et ava see siis uuesti.
install = Paigalda
update-download-failed = Uuendust ei õnnestunud alla laadida. Kontrolli ühendust ja proovi uuesti.
update-install-failed = Android ei saanud uuendust paigaldada.
log-copied = Logi kopeeritud
log-copied-details = See sisaldab sinu asukohta ja lähedal olevaid peatusi, nii et mõtle, kellega seda jagad.
ok = OK

## Settings

general = Üldine
departures = Väljumised
updates = Uuendused
language = Keel
system-language = Süsteemi keel
start-page = Avaleht
nearby-distance = Läheduse kaugus
meters = { $count } m
kilometers = { $whole }{ $tenth ->
        [0] {""}
       *[other] ,{ $tenth }
    } km
transport = Transport
all-transport = Kõik
buses = Bussid
trams = Trammid
trolleybuses = Trollid
live-times = Väljumisajad
minutes-left = 5 min pärast
clock-time = 12:45
check-updates = Otsi uuendusi
timetables = Sõiduplaanid
downloading = Allalaadimine…
download-failed = Ei õnnestunud

## Developer settings

developer = Arendaja valikud
developer-mode = Arendajarežiim
permissions = Õigused
location = Asukoht
precise = Täpne
approximate = Ligikaudne
install-updates = Uuenduste paigaldamine
allowed = Lubatud
not-allowed = Keelatud
taps-left = { $count ->
    [one] Arendajarežiimini veel { $count } puudutus
   *[other] Arendajarežiimini veel { $count } puudutust
}
detailed-log = Üksikasjalik logi
stop-ids = Peatuste ID-d
fixed-location = Asukoht
fixed-location-off = Väljas
far-from-stops = { $place } (peatusi pole)
custom-place = Kohandatud
latitude = Laiuskraad
longitude = Pikkuskraad
paste-hint = Mõlema kleepimine, laiuskraad ees, täidab mõlemad väljad.
use-location = Kasuta seda asukohta
saved-logs = Salvestatud logid
this-session = See seanss
kilobytes = { $count } kB
log-failed = Logi ei saa lugeda: { $error }
log-empty = Logi on tühi

## Dates

today-at = Täna, { $time }
day-at = { $day }. { $month }, { $time }
day-of-year = { $day }. { $month } { $year }
month = { $number ->
    [1] jaan
    [2] veebr
    [3] märts
    [4] apr
    [5] mai
    [6] juuni
    [7] juuli
    [8] aug
    [9] sept
    [10] okt
    [11] nov
   *[12] dets
}
