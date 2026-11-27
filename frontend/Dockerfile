FROM nginx:stable-alpine
COPY index.html app.mjs model.mjs styles.css schema.json /usr/share/nginx/html/
COPY config.js.template /etc/nro/config.js.template
COPY docker-entrypoint.sh /docker-entrypoint.d/40-nro-config.sh
COPY nginx.conf /etc/nginx/conf.d/default.conf
RUN chmod +x /docker-entrypoint.d/40-nro-config.sh
ENV NRO_API_BASE=""
EXPOSE 80
