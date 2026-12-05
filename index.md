---
layout: default
---

{%- comment -%}
The page. Every line marked {: .ph } is placeholder text to replace with your own (then delete the marker).
Pictures and clips: put the file name of a release asset (joined to media_url in _config.yml),
or a path starting with "/" for a file in this site. The files under assets/placeholders/ are stand-ins.
{%- endcomment -%}

<section id="about" class="hero band" markdown="1">
<div class="hero-text" markdown="1">

<h1 class="logo"><img src="{{ '/assets/logo/title.png' | relative_url }}" alt="{{ site.title }}" width="1625" height="512"></h1>

Placeholder: one or two sentences saying what this is and who it is for.
{: .ph .lede }
</div>

<div class="about-text" markdown="1">

Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.
{: .ph }

Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.
{: .ph }
</div>

<aside class="notice" markdown="1">

#### AI use disclosure

Placeholder: how AI was used in making this project, and what was written or checked by people.
{: .ph }
</aside>

{% include compare.html before="/assets/placeholders/original.svg" after="/assets/placeholders/port-wide.svg" alt="Placeholder: describe the scene" caption="Placeholder: what the comparison shows." %}

</section>

<section id="features" class="band band-alt" markdown="1">

## Features

Placeholder: a short introduction to the improvements.
{: .ph }

### Placeholder group: picture

<div class="grid" markdown="1">
<article class="card" markdown="1">
{% include compare.html before="/assets/placeholders/original.svg" after="/assets/placeholders/port.svg" ratio="4/3" alt="Placeholder" %}
#### Placeholder feature
Placeholder: what the player gets.
{: .ph }
</article>
<article class="card" markdown="1">
{% include compare.html before="/assets/placeholders/original.svg" after="/assets/placeholders/port.svg" ratio="4/3" alt="Placeholder" %}
#### Placeholder feature
Placeholder: what the player gets.
{: .ph }
</article>
<article class="card" markdown="1">
![Placeholder]({{ "/assets/placeholders/port.svg" | relative_url }})
#### Placeholder feature
Placeholder: a feature shown by one picture.
{: .ph }
</article>
</div>

### Placeholder group: interface

<div class="grid" markdown="1">
<article class="card" markdown="1">
![Placeholder]({{ "/assets/placeholders/port.svg" | relative_url }})
#### Placeholder feature
Placeholder: what the player gets.
{: .ph }
</article>
<article class="card" markdown="1">
![Placeholder]({{ "/assets/placeholders/port.svg" | relative_url }})
#### Placeholder feature
Placeholder: what the player gets.
{: .ph }
</article>
</div>

<details class="all" markdown="1">
<summary>Placeholder: the full list of changes</summary>

- Placeholder: one line per feature, grouped as you like
- Placeholder
- Placeholder

</details>

</section>

<section id="videos" class="band" markdown="1">

## Videos

{% include video.html src="/assets/placeholders/clip.mp4" poster="/assets/placeholders/port.svg" loop="true" caption="Placeholder: a short silent loop (smooth motion)." %}

{%- comment -%} A YouTube video instead: {% include youtube.html id="VIDEO_ID" title="What it shows" %} {%- endcomment -%}

</section>

<section id="download" class="band band-alt" markdown="1">

## Download

<p class="actions">
  {%- for d in site.downloads %}
  {%- capture icon %}<span class="ico" style="-webkit-mask-image: url('{{ "/assets/icons/" | append: d.icon | append: ".svg" | relative_url }}'); mask-image: url('{{ "/assets/icons/" | append: d.icon | append: ".svg" | relative_url }}')" aria-hidden="true"></span>{% endcapture %}
  {%- if d.url != "" %}<a class="btn" href="{{ d.url }}">{{ icon }}{{ d.title }}</a>{% else %}<span class="btn btn-off" aria-disabled="true">{{ icon }}{{ d.title }}</span>{% endif %}
  {%- endfor %}
  <a class="btn btn-ghost" href="{{ site.repo_url }}"><span class="ico" style="-webkit-mask-image: url('{{ "/assets/icons/github.svg" | relative_url }}'); mask-image: url('{{ "/assets/icons/github.svg" | relative_url }}')" aria-hidden="true"></span>GitHub</a>
</p>

Placeholder: what players need before downloading (their own copy of the game).
{: .ph .note }

1. Placeholder: step one.
2. Placeholder: step two.
3. Placeholder: step three.
{: .steps .ph }

</section>
