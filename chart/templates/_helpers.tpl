{{/* The name everything of this installation begins with. */}}
{{- define "away.name" -}}
{{- if contains "away" .Release.Name -}}
{{- .Release.Name | trunc 50 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-away" .Release.Name | trunc 50 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}

{{/* Whether Away keeps the passwords of machines in its own store: where it is not told
otherwise and people sign in, since the issuer checks a person's sign-in before it opens one. */}}
{{- define "away.keeps" -}}
{{- if and .Values.keeping.enabled .Values.signIn.service -}}true{{- end -}}
{{- end -}}

{{/* The Secret that holds the key what Away keeps is sealed to: the issuer reads its key,
the server its certificate. */}}
{{- define "away.keepingSecret" -}}
{{- .Values.keeping.secretName | default (printf "%s-keeping" (include "away.name" .)) -}}
{{- end -}}

{{/* Whether the issuer answers the gateway: for a domain, for kept secrets of a folder, or
for Away's own store. */}}
{{- define "away.issuerAnswers" -}}
{{- if or .Values.domain.name .Values.keptSecrets.secretName (include "away.keeps" .) -}}true{{- end -}}
{{- end -}}

{{/* A serial-only installation does not run a browser. */}}
{{- define "away.viewer" -}}
{{- range .Values.console.controllers -}}
{{- if .kvm -}}true{{- break -}}{{- end -}}
{{- end -}}
{{- end -}}

{{/* The labels that pick this installation's pods, and one part of them. */}}
{{- define "away.picks" -}}
app.kubernetes.io/name: away
app.kubernetes.io/instance: {{ .root.Release.Name }}
{{- with .part }}
app.kubernetes.io/component: {{ . }}
{{- end }}
{{- end -}}

{{/* The labels every object carries. */}}
{{- define "away.labels" -}}
{{ include "away.picks" . }}
app.kubernetes.io/version: {{ .root.Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .root.Release.Service }}
helm.sh/chart: {{ printf "%s-%s" .root.Chart.Name .root.Chart.Version | replace "+" "_" }}
{{- end -}}

{{/* The image: by its digest where one is given, by its tag otherwise. */}}
{{- define "away.image" -}}
{{- if .Values.image.digest -}}
{{ .Values.image.repository }}@{{ .Values.image.digest }}
{{- else -}}
{{ .Values.image.repository }}:{{ .Values.image.tag | default .Chart.AppVersion }}
{{- end -}}
{{- end -}}

{{/*
One part: its account, which may ask the cluster for nothing, and its workload. Every
part runs the one image as an ordinary user, with files it can't write and no
capabilities, so it fits the strictest profile a cluster has.
  root   the chart's context
  part   server, gateway or issuer
  port     where it answers what it is there for, if it has such an address
  named    that port's name
  more     further ports it answers on: a list, each with its name and its number
  told     what it is told through its environment: a list of names and values
  mounts   the files it is given: a list of volumes, each with where it is mounted
*/}}
{{- define "away.part" -}}
{{- $name := printf "%s-%s" (include "away.name" .root) .part -}}
{{- $values := index .root.Values .part -}}
{{- $viewer := and (eq .part "gateway") (include "away.viewer" .root) -}}
{{- $settings := .root.Values.video | default dict -}}
{{- $video := and (eq .part "gateway") $settings.enabled -}}
{{- $selector := deepCopy (.root.Values.nodeSelector | default dict) -}}
{{- $tolerations := .root.Values.tolerations | default list -}}
{{- if $video -}}
{{- range $labels := list $settings.nodeSelector (dict "kubernetes.io/os" "linux" "kubernetes.io/arch" "amd64") -}}
{{- range $key, $val := $labels -}}
{{- if and (hasKey $selector $key) (ne (get $selector $key) $val) -}}
{{- fail (printf "video requires a compatible nodeSelector for %s" $key) -}}
{{- end -}}
{{- $_ := set $selector $key $val -}}
{{- end -}}
{{- end -}}
{{- $tolerations = append $tolerations (dict "key" "nvidia.com/gpu" "operator" "Exists" "effect" "NoSchedule") -}}
{{- end -}}
apiVersion: v1
kind: ServiceAccount
metadata:
  name: {{ $name }}
  labels:
    {{- include "away.labels" . | nindent 4 }}
automountServiceAccountToken: false
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: {{ $name }}
  labels:
    {{- include "away.labels" . | nindent 4 }}
spec:
  replicas: 1
  {{- if and (eq .part "gateway") (or .root.Values.mcp.enabled $video) }}
  # Keep one control registry and avoid needing a second GPU during updates.
  strategy:
    type: Recreate
  {{- end }}
  selector:
    matchLabels:
      {{- include "away.picks" . | nindent 6 }}
  template:
    metadata:
      labels:
        {{- include "away.labels" . | nindent 8 }}
    spec:
      serviceAccountName: {{ $name }}
      automountServiceAccountToken: false
      {{- with .root.Values.image.pullSecrets }}
      imagePullSecrets:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      securityContext:
        runAsNonRoot: true
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: {{ .part }}
          image: {{ include "away.image" .root | quote }}
          imagePullPolicy: {{ .root.Values.image.pullPolicy }}
          args: [{{ .part | quote }}]
          ports:
            {{- if .port }}
            - name: {{ .named }}
              containerPort: {{ .port }}
            {{- end }}
            {{- range .more }}
            - name: {{ .name }}
              containerPort: {{ .port }}
            {{- end }}
            - name: health
              containerPort: 9090
          {{- with .told }}
          env:
            {{- toYaml . | nindent 12 }}
          {{- end }}
          {{- if .mounts }}
          volumeMounts:
            {{- range .mounts }}
            - name: {{ .volume.name }}
              mountPath: {{ .at }}
              readOnly: true
            {{- end }}
          {{- end }}
          livenessProbe:
            httpGet:
              path: /livez
              port: health
          readinessProbe:
            httpGet:
              path: /readyz
              port: health
            periodSeconds: 5
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: [ALL]
          {{- with $values.resources }}
          resources:
            {{- toYaml . | nindent 12 }}
          {{- end }}
        {{- if $video }}
        {{- /* Both images run as UID 65532 unless the platform assigns the pod a UID. */}}
        - name: video
          image: {{ $settings.image | quote }}
          imagePullPolicy: {{ .root.Values.image.pullPolicy }}
          env:
            - name: AWAY_H264_SOCKET
              value: /run/away/video/encode.sock
          securityContext:
            runAsNonRoot: true
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: [ALL]
          volumeMounts:
            - name: video
              mountPath: /run/away/video
          {{- $resources := $settings.resources | default dict }}
          resources:
            requests:
              {{- merge (dict "nvidia.com/gpu" 1) ($resources.requests | default dict) | toYaml | nindent 14 }}
            limits:
              {{- merge (dict "nvidia.com/gpu" 1) ($resources.limits | default dict) | toYaml | nindent 14 }}
        {{- end }}
        {{- if $viewer }}
        - name: ami-viewer
          image: {{ required "console.viewer.image is required for KVM" .root.Values.console.viewer.image | quote }}
          imagePullPolicy: {{ .root.Values.image.pullPolicy }}
          env:
            - name: HOME
              value: /tmp
          securityContext:
            runAsNonRoot: true
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: [ALL]
            {{- with .root.Values.console.viewer.seccompProfile }}
            seccompProfile:
              type: Localhost
              localhostProfile: {{ . | quote }}
            {{- end }}
          volumeMounts:
            - name: console
              mountPath: /run/away/console
            - name: viewer-tmp
              mountPath: /tmp
          {{- with .root.Values.console.viewer.resources }}
          resources:
            {{- toYaml . | nindent 12 }}
          {{- end }}
        {{- end }}
      {{- if .mounts }}
      volumes:
        {{- range .mounts }}
        - {{ toYaml .volume | indent 10 | trim }}
        {{- end }}
        {{- if $viewer }}
        - name: viewer-tmp
          emptyDir:
            medium: Memory
            sizeLimit: 256Mi
        {{- end }}
      {{- end }}
      {{- with $selector }}
      nodeSelector:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      {{- with $tolerations }}
      tolerations:
        {{- toYaml . | nindent 8 }}
      {{- end }}
{{- end -}}
