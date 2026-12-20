# Tienda de ejemplo en Rust

Tienda de ejemplo sobre la [Storefront API de Ecomiq](https://docs.ecomiq.pe/es/docs/storefront), hecha con Axum y plantillas Askama. Las páginas se arman en el servidor; el JavaScript solo agrega los botones de cantidad y carga provincias y distritos al elegir la dirección.

Incluye catálogo con búsqueda, ficha de producto, carrito, checkout en tres pasos (datos, envío y pago) y la página del pedido con su estado y cómo pagarlo. El diseño es el del tema Básico de Ecomiq.

## Requisitos

- Rust 1.88 o superior.
- Una tienda en Ecomiq.

## Cómo correrla

```bash
cp .env.example .env
```

Escribe el slug de tu tienda en `ECOMIQ_STORE` y arranca:

```bash
cargo run
```

La tienda queda en http://127.0.0.1:4000.

## Configuración

| Variable | Qué es | Por defecto |
| --- | --- | --- |
| `ECOMIQ_STORE` | Slug o dominio de la tienda. Va en el header `x-Store-Domain` de cada llamada. | Obligatoria |
| `ECOMIQ_API_URL` | URL de la Storefront API. | `https://storefront.ecomiq.pe` |
| `HOST` | Dirección donde escucha el servidor. | `127.0.0.1` |
| `PORT` | Puerto. | `4000` |

## Dónde está cada cosa

- `src/ecomiq.rs`: cliente de la Storefront API y sus tipos.
- `src/handlers.rs`: una función por ruta.
- `src/money.rs`: formato de precios según moneda y país.
- `templates/`: páginas en Askama.
- `public/`: CSS, JavaScript y fuentes.

El carrito vive en la API. La tienda solo guarda su token en la cookie `ecomiq_cart`.

## Lo que no hace

- Pagos con tarjeta dentro de la página (`checkoutMode: embedded`): la demo no los muestra.
- Cuentas de cliente, cupones y horarios de entrega.
- Las pasarelas que redirigen devuelven al comprador al dominio principal de la tienda (`/orders/{token}/payment-return`). Para que vuelva a esta demo, publícala en ese dominio.

## Pruebas

```bash
cargo test
```

## Créditos

- Fuente [Instrument Sans](https://github.com/Instrument/instrument-sans), con licencia SIL Open Font License 1.1 (`licenses/instrument-sans.txt`).
- Íconos de [Iconoir](https://iconoir.com), con licencia MIT (`licenses/iconoir.txt`).

## Licencia

Código con licencia [MIT](LICENSE).
